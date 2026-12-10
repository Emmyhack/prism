use super::{
    API_VERSION, Command, ExecutionError, ExecutionLimits, ExternalScriptRunner,
    PermissionGrantError, PermissionGrantSet, ProcessError, ProcessLimits, ProtocolError,
    RecipePermission, RecipeRequest, Request, RuntimeBundleError, RuntimeBundleManifest,
    ScriptWorker, TransactionDebugger, TransactionRequest, TypeScriptCompiler,
};
use prism_commands::CommandEngine;
use prism_project::Project;
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

#[test]
fn rejects_unknown_api_version_before_command_execution() -> Result<(), serde_json::Error> {
    let json = r#"{
            "requestId":"req-1",
            "apiVersion":"999",
            "operation":{"type":"createSequence","id":"00000000-0000-0000-0000-000000000001","name":"Main"}
        }"#;
    let request: Request = serde_json::from_str(json)?;
    assert!(matches!(
        request.into_command(),
        Err(ProtocolError::UnsupportedApiVersion { requested }) if requested == "999"
    ));
    Ok(())
}

#[test]
fn accepts_current_api_version() -> Result<(), serde_json::Error> {
    let json = format!(
        r#"{{"requestId":"req-1","apiVersion":"{API_VERSION}","operation":{{"type":"createSequence","id":"00000000-0000-0000-0000-000000000001","name":"Main"}}}}"#
    );
    let request: Request = serde_json::from_str(&json)?;
    assert!(request.into_command().is_ok());
    Ok(())
}

#[test]
fn protocol_sets_validated_sequence_canvas() -> Result<(), Box<dyn std::error::Error>> {
    let sequence_id = "00000000-0000-0000-0000-000000000001";
    let json = format!(
        r#"{{"requestId":"canvas","apiVersion":"{API_VERSION}","operation":{{"type":"setSequenceCanvas","sequenceId":"{sequence_id}","width":1280,"height":720}}}}"#
    );
    let request: Request = serde_json::from_str(&json)?;
    let mut project = Project::new("Protocol");
    let create: Request = serde_json::from_str(&format!(
        r#"{{"requestId":"create","apiVersion":"{API_VERSION}","operation":{{"type":"createSequence","id":"{sequence_id}","name":"Main"}}}}"#
    ))?;
    CommandEngine::execute(&mut project, create.into_command()?)?;
    CommandEngine::execute(&mut project, request.into_command()?)?;
    let id = prism_core::SequenceId::from_uuid(Uuid::parse_str(sequence_id)?);
    assert_eq!(
        project.sequence_canvas(id),
        Some(prism_project::SequenceCanvas::new(1_280, 720)?)
    );
    Ok(())
}

#[test]
fn converts_atomic_batch_and_preserves_dry_run() -> Result<(), Box<dyn std::error::Error>> {
    let json = format!(
        r#"{{
                "requestId":"req-2",
                "apiVersion":"{API_VERSION}",
                "expectedRevision":7,
                "label":"Prepare timeline",
                "dryRun":true,
                "operations":[
                    {{"type":"createSequence","id":"00000000-0000-0000-0000-000000000001","name":"Main"}},
                    {{"type":"createSequence","id":"00000000-0000-0000-0000-000000000002","name":"Social"}}
                ]
            }}"#
    );
    let request: TransactionRequest = serde_json::from_str(&json)?;
    let transaction = request.into_transaction()?;
    assert!(transaction.dry_run);
    assert_eq!(transaction.expected_revision, 7);
    assert_eq!(transaction.label, "Prepare timeline");
    assert_eq!(transaction.commands.len(), 2);
    Ok(())
}

#[test]
fn converts_track_reorder_operation() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "reorder",
        "apiVersion": API_VERSION,
        "operation": {
            "type": "reorderTrack",
            "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "destinationIndex": 1
        }
    }))?;
    assert!(request.into_command().is_ok());
    Ok(())
}

#[test]
fn converts_sequence_rename_duplicate_and_delete() -> Result<(), Box<dyn std::error::Error>> {
    let id = "00000000-0000-0000-0000-000000000001";
    let sequence_id = prism_core::SequenceId::from_uuid(Uuid::parse_str(id)?);
    for (operation, expected) in [
        (
            serde_json::json!({"type": "renameSequence", "sequenceId": id, "name": "Cut 2"}),
            prism_commands::Command::RenameSequence {
                sequence_id,
                name: "Cut 2".to_owned(),
            },
        ),
        (
            serde_json::json!({"type": "duplicateSequence", "sequenceId": id, "id": id, "name": "B"}),
            prism_commands::Command::DuplicateSequence {
                sequence_id,
                id: sequence_id,
                name: "B".to_owned(),
            },
        ),
        (
            serde_json::json!({"type": "nestSequence", "id": id, "sequenceId": id}),
            prism_commands::Command::NestSequence {
                id: prism_core::MediaAssetId::from_uuid(Uuid::parse_str(id)?),
                sequence_id,
            },
        ),
        (
            serde_json::json!({"type": "deleteSequence", "sequenceId": id}),
            prism_commands::Command::DeleteSequence { sequence_id },
        ),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "sequence",
            "apiVersion": API_VERSION,
            "operation": operation
        }))?;
        assert_eq!(
            format!("{:?}", request.into_command()?),
            format!("{expected:?}")
        );
    }
    Ok(())
}

#[test]
fn converts_track_visibility_and_mute_operations() -> Result<(), Box<dyn std::error::Error>> {
    for operation in [
        serde_json::json!({"type": "setTrackVisible", "sequenceId": "00000000-0000-0000-0000-000000000001", "trackId": "00000000-0000-0000-0000-000000000002", "visible": false}),
        serde_json::json!({"type": "setTrackMuted", "sequenceId": "00000000-0000-0000-0000-000000000001", "trackId": "00000000-0000-0000-0000-000000000002", "muted": false}),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "track-state",
            "apiVersion": API_VERSION,
            "operation": operation
        }))?;
        assert!(request.into_command().is_ok());
    }
    Ok(())
}

#[test]
fn converts_delete_track_and_move_clip_to_track_operations()
-> Result<(), Box<dyn std::error::Error>> {
    use prism_commands::Command;
    let sequence = "00000000-0000-0000-0000-000000000001";
    for (operation, expected) in [
        (
            serde_json::json!({"type": "deleteTrack", "sequenceId": sequence, "trackId": "00000000-0000-0000-0000-000000000002"}),
            "deleteTrack",
        ),
        (
            serde_json::json!({"type": "moveClipToTrack", "sequenceId": sequence, "clipId": "00000000-0000-0000-0000-000000000003",
                               "fromTrackId": "00000000-0000-0000-0000-000000000002", "toTrackId": "00000000-0000-0000-0000-000000000004",
                               "timelineStart": {"value": 3, "timescale": 2}}),
            "moveClipToTrack",
        ),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": expected, "apiVersion": API_VERSION, "operation": operation
        }))?;
        match request.into_command()? {
            Command::DeleteTrack { .. } => assert_eq!(expected, "deleteTrack"),
            Command::MoveClipToTrack { timeline_start, .. } => {
                assert_eq!(expected, "moveClipToTrack");
                assert_eq!(timeline_start, prism_timeline::RationalTime::new(3, 2)?);
            }
            other => return Err(format!("unexpected command {other:?}").into()),
        }
    }
    Ok(())
}

#[test]
fn converts_sequence_frame_rate_operation() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "rate", "apiVersion": API_VERSION,
        "operation": {"type": "setSequenceFrameRate", "sequenceId": "00000000-0000-0000-0000-000000000001",
                      "frameRate": {"value": 30000, "timescale": 1001}}
    }))?;
    let Command::SetSequenceFrameRate { frame_rate, .. } = request.into_command()? else {
        return Err("expected SetSequenceFrameRate".into());
    };
    assert_eq!(
        frame_rate,
        prism_timeline::RationalTime::new(30_000, 1_001)?
    );
    Ok(())
}

#[test]
fn converts_audio_control_operations() -> Result<(), Box<dyn std::error::Error>> {
    use prism_commands::AudioCommand;
    let seq = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let clip = "00000000-0000-0000-0000-000000000003";
    let operations = [
        serde_json::json!({"type": "setTrackGain", "sequenceId": seq, "trackId": track, "gain": 0.5}),
        serde_json::json!({"type": "setTrackPan", "sequenceId": seq, "trackId": track, "pan": -1.0}),
        serde_json::json!({"type": "setTrackSolo", "sequenceId": seq, "trackId": track, "solo": true}),
        serde_json::json!({"type": "setClipFades", "sequenceId": seq, "trackId": track, "clipId": clip,
                           "fadeIn": {"value": 1, "timescale": 2}, "fadeOut": {"value": 0, "timescale": 1}}),
        serde_json::json!({"type": "setMasterGain", "sequenceId": seq, "gain": 2.0}),
        serde_json::json!({"type": "setTrackEffects", "sequenceId": seq, "trackId": track,
                           "stereoWidth": 1.5, "invertPolarity": true}),
        serde_json::json!({"type": "setTrackLimiter", "sequenceId": seq, "trackId": track, "ceilingDb": null}),
        serde_json::json!({"type": "setTrackDucking", "sequenceId": seq, "trackId": track,
                           "ducking": {"depthDb": 18.0}}),
        serde_json::json!({"type": "setTrackDucking", "sequenceId": seq, "trackId": track, "voice": true}),
    ];
    let mut commands = Vec::new();
    for operation in operations {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "audio",
            "apiVersion": API_VERSION,
            "operation": operation
        }))?;
        let Command::Audio(command) = request.into_command()? else {
            return Err("audio operation did not convert to Command::Audio".into());
        };
        commands.push(command);
    }
    assert!(
        matches!(commands[0], AudioCommand::SetTrackGain { gain, .. } if (gain - 0.5).abs() < f32::EPSILON)
    );
    assert!(
        matches!(commands[1], AudioCommand::SetTrackPan { pan, .. } if (pan + 1.0).abs() < f32::EPSILON)
    );
    assert!(matches!(
        commands[2],
        AudioCommand::SetTrackSolo { solo: true, .. }
    ));
    let AudioCommand::SetClipFades {
        clip_id,
        fade_in,
        fade_out,
        ..
    } = &commands[3]
    else {
        return Err("expected setClipFades".into());
    };
    assert_eq!(clip_id.as_uuid().to_string(), clip);
    assert_eq!(*fade_in, prism_timeline::RationalTime::new(1, 2)?);
    assert_eq!(*fade_out, prism_timeline::RationalTime::ZERO);
    assert!(
        matches!(commands[4], AudioCommand::SetMasterGain { gain, .. } if (gain - 2.0).abs() < f32::EPSILON)
    );
    assert!(
        matches!(commands[5], AudioCommand::SetTrackEffects { stereo_width, invert_polarity: true, .. }
            if (stereo_width - 1.5).abs() < f32::EPSILON)
    );
    assert!(matches!(
        commands[6],
        AudioCommand::SetTrackLimiter {
            ceiling_db: None,
            ..
        }
    ));
    let default = prism_project::Ducking::default();
    assert!(matches!(
        commands[7],
        AudioCommand::SetTrackDucking { voice: false, ducking: Some(ducking), .. }
            if ducking == prism_project::Ducking { depth_db: 18.0, ..default }
    ));
    assert!(matches!(
        commands[8],
        AudioCommand::SetTrackDucking {
            voice: true,
            ducking: None,
            ..
        }
    ));
    Ok(())
}

#[test]
fn converts_marker_operations() -> Result<(), Box<dyn std::error::Error>> {
    for operation in [
        serde_json::json!({"type": "addMarker", "sequenceId": "00000000-0000-0000-0000-000000000001", "id": "00000000-0000-0000-0000-000000000002", "time": {"value": 3, "timescale": 2}, "label": "Beat"}),
        serde_json::json!({"type": "deleteMarker", "sequenceId": "00000000-0000-0000-0000-000000000001", "markerId": "00000000-0000-0000-0000-000000000002"}),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "marker",
            "apiVersion": API_VERSION,
            "operation": operation
        }))?;
        assert!(request.into_command().is_ok());
    }
    Ok(())
}

#[test]
fn converts_title_operations_and_executes_through_command_engine()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence_id = "00000000-0000-0000-0000-000000000001";
    let title_id = "00000000-0000-0000-0000-000000000002";
    let title = serde_json::json!({
        "id": title_id,
        "text": "Prism",
        "fontFamily": "Inter",
        "fontSize": 64.0,
        "fontWeight": "bold",
        "alignment": "center",
        "fill": {"red": 1.0, "green": 0.8, "blue": 0.2, "alpha": 1.0},
        "stroke": {"color": {"red": 0.0, "green": 0.0, "blue": 0.0, "alpha": 1.0}, "width": 2.0},
        "background": null,
        "start": {"value": 1, "timescale": 2},
        "duration": {"value": 3, "timescale": 1}
    });
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "titles",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Create title",
        "dryRun": false,
        "operations": [
            {"type": "createSequence", "id": sequence_id, "name": "Main"},
            {"type": "addTitle", "sequenceId": sequence_id, "title": title}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol title");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?;
    assert_eq!(sequence.titles[0].text, "Prism");

    for operation in [
        serde_json::json!({"type": "updateTitle", "sequenceId": sequence_id, "title": title}),
        serde_json::json!({"type": "deleteTitle", "sequenceId": sequence_id, "titleId": title_id}),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "title-change", "apiVersion": API_VERSION, "operation": operation
        }))?;
        assert!(request.into_command().is_ok());
    }
    Ok(())
}

#[test]
fn converts_duplicate_clip_operation() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "duplicate",
        "apiVersion": API_VERSION,
        "operation": {
            "type": "duplicateClip",
            "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "clipId": "00000000-0000-0000-0000-000000000003",
            "newClipId": "00000000-0000-0000-0000-000000000004",
            "timelineStart": {"value": 4, "timescale": 1}
        }
    }))?;
    assert!(request.into_command().is_ok());
    Ok(())
}

#[test]
fn converts_clip_transform_operation() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "transform",
        "apiVersion": API_VERSION,
        "operation": {
            "type": "setClipTransform",
            "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "clipId": "00000000-0000-0000-0000-000000000003",
            "transform": {
                "positionX": 80.0, "positionY": -20.0,
                "scaleX": 1.2, "scaleY": 0.8,
                "rotationDegrees": 15.0, "anchorX": 0.5, "anchorY": 0.5,
                "opacity": 0.75, "cropLeft": 0.1, "cropTop": 0.0,
                "cropRight": 0.0, "cropBottom": 0.0
            }
        }
    }))?;
    assert!(request.into_command().is_ok());
    Ok(())
}

#[test]
fn converts_clip_keyframe_operations() -> Result<(), Box<dyn std::error::Error>> {
    for operation in [
        serde_json::json!({
            "type": "setClipKeyframe", "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "clipId": "00000000-0000-0000-0000-000000000003", "property": "opacity",
            "time": {"value": 1, "timescale": 2}, "value": 0.5, "interpolation": "easeInOut"
        }),
        serde_json::json!({
            "type": "deleteClipKeyframe", "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "clipId": "00000000-0000-0000-0000-000000000003", "property": "opacity",
            "time": {"value": 1, "timescale": 2}
        }),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "keyframe", "apiVersion": API_VERSION, "operation": operation
        }))?;
        assert!(request.into_command().is_ok());
    }
    Ok(())
}

#[test]
fn converts_ripple_delete_operation() -> Result<(), Box<dyn std::error::Error>> {
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "ripple",
        "apiVersion": API_VERSION,
        "operation": {
            "type": "rippleDelete",
            "sequenceId": "00000000-0000-0000-0000-000000000001",
            "trackId": "00000000-0000-0000-0000-000000000002",
            "clipId": "00000000-0000-0000-0000-000000000003"
        }
    }))?;
    assert!(request.into_command().is_ok());
    Ok(())
}

#[test]
fn converts_link_operations() -> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let link = "00000000-0000-0000-0000-000000000009";
    let clips = [
        "00000000-0000-0000-0000-000000000003",
        "00000000-0000-0000-0000-000000000004",
    ];
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "link", "apiVersion": API_VERSION,
        "operation": {"type": "linkClips", "sequenceId": sequence, "linkId": link, "clipIds": clips}
    }))?;
    let Command::LinkClips {
        link_id, clip_ids, ..
    } = request.into_command()?
    else {
        return Err("linkClips did not convert to LinkClips".into());
    };
    assert_eq!(link_id.as_uuid().to_string(), link);
    assert_eq!(
        clip_ids
            .iter()
            .map(|id| id.as_uuid().to_string())
            .collect::<Vec<_>>(),
        clips
    );
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "unlink", "apiVersion": API_VERSION,
        "operation": {"type": "unlinkClips", "sequenceId": sequence, "linkId": link}
    }))?;
    assert!(matches!(
        request.into_command()?,
        Command::UnlinkClips { link_id, .. } if link_id.as_uuid().to_string() == link
    ));
    Ok(())
}

#[test]
fn converts_group_operations() -> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let clips = serde_json::json!([
        {"trackId": "00000000-0000-0000-0000-000000000002", "clipId": "00000000-0000-0000-0000-000000000003"},
        {"trackId": "00000000-0000-0000-0000-000000000004", "clipId": "00000000-0000-0000-0000-000000000005"}
    ]);
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "move", "apiVersion": API_VERSION,
        "operation": {"type": "moveClips", "sequenceId": sequence, "clips": clips,
                      "delta": {"value": -1, "timescale": 2}}
    }))?;
    let Command::MoveClips {
        clips: moved,
        delta,
        ..
    } = request.into_command()?
    else {
        return Err("moveClips did not convert to MoveClips".into());
    };
    assert_eq!(delta, prism_timeline::RationalTime::new(-1, 2)?);
    assert_eq!(moved.len(), 2);
    assert_eq!(
        moved[1].clip_id.as_uuid().to_string(),
        "00000000-0000-0000-0000-000000000005"
    );
    assert_eq!(
        moved[1].track_id.as_uuid().to_string(),
        "00000000-0000-0000-0000-000000000004"
    );
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "delete", "apiVersion": API_VERSION,
        "operation": {"type": "deleteClips", "sequenceId": sequence, "clips": clips}
    }))?;
    assert!(matches!(
        request.into_command()?,
        Command::DeleteClips { clips, .. } if clips.len() == 2
    ));
    Ok(())
}

#[test]
fn converts_ripple_trim_operation() -> Result<(), Box<dyn std::error::Error>> {
    for (edge, expected) in [
        ("start", prism_commands::ClipEdge::Start),
        ("end", prism_commands::ClipEdge::End),
    ] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "ripple-trim", "apiVersion": API_VERSION,
            "operation": {"type": "rippleTrim", "sequenceId": "00000000-0000-0000-0000-000000000001",
                          "trackId": "00000000-0000-0000-0000-000000000002",
                          "clipId": "00000000-0000-0000-0000-000000000003",
                          "edge": edge, "delta": {"value": -1, "timescale": 30}}
        }))?;
        let Command::RippleTrim { edge, delta, .. } = request.into_command()? else {
            return Err("rippleTrim did not convert to RippleTrim".into());
        };
        assert_eq!(edge, expected);
        assert_eq!(delta, prism_timeline::RationalTime::new(-1, 30)?);
    }
    Ok(())
}

#[test]
fn converts_linked_split_and_duplicate_ids() -> Result<(), Box<dyn std::error::Error>> {
    let ids = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    let linked = serde_json::json!([{"clipId": ids(4), "newClipId": ids(5)}]);
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "split", "apiVersion": API_VERSION,
        "operation": {"type": "splitClip", "sequenceId": ids(1), "trackId": ids(2),
                      "clipId": ids(3), "rightClipId": ids(6),
                      "timelinePosition": {"value": 1, "timescale": 1},
                      "linkedIds": linked, "newLinkId": ids(9)}
    }))?;
    let Command::SplitClip {
        linked_ids,
        new_link_id,
        ..
    } = request.into_command()?
    else {
        return Err("splitClip did not convert to SplitClip".into());
    };
    assert_eq!(linked_ids.len(), 1);
    assert_eq!(linked_ids[0].clip_id.as_uuid().to_string(), ids(4));
    assert_eq!(linked_ids[0].new_clip_id.as_uuid().to_string(), ids(5));
    assert_eq!(new_link_id.map(|id| id.as_uuid().to_string()), Some(ids(9)));

    // Requests written before linked IDs existed still convert.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "duplicate", "apiVersion": API_VERSION,
        "operation": {"type": "duplicateClip", "sequenceId": ids(1), "trackId": ids(2),
                      "clipId": ids(3), "newClipId": ids(7),
                      "timelineStart": {"value": 4, "timescale": 1}}
    }))?;
    assert!(matches!(
        request.into_command()?,
        Command::DuplicateClip { linked_ids, new_link_id: None, .. } if linked_ids.is_empty()
    ));
    Ok(())
}

#[test]
fn converts_insert_and_overwrite_edits() -> Result<(), Box<dyn std::error::Error>> {
    let ids = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    let placement = serde_json::json!({"trackId": ids(2), "clipId": ids(3), "mediaId": ids(4),
        "sourceStart": {"value": 0, "timescale": 1}, "sourceDuration": {"value": 3, "timescale": 2}});
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "insert", "apiVersion": API_VERSION,
        "operation": {"type": "insertEdit", "sequenceId": ids(1),
                      "time": {"value": 2, "timescale": 1}, "placements": [placement],
                      "splitIds": [{"clipId": ids(5), "newClipId": ids(6)}],
                      "splitLinkIds": [{"linkId": ids(7), "newLinkId": ids(8)}],
                      "linkId": ids(9)}
    }))?;
    let Command::InsertEdit {
        placements,
        split_ids,
        split_link_ids,
        link_id,
        ..
    } = request.into_command()?
    else {
        return Err("insertEdit did not convert to InsertEdit".into());
    };
    assert_eq!(
        placements[0].source_duration,
        prism_timeline::RationalTime::new(3, 2)?
    );
    assert_eq!(placements[0].media_id.as_uuid().to_string(), ids(4));
    assert_eq!(split_ids[0].new_clip_id.as_uuid().to_string(), ids(6));
    assert_eq!(split_link_ids[0].new_link_id.as_uuid().to_string(), ids(8));
    assert_eq!(link_id.map(|id| id.as_uuid().to_string()), Some(ids(9)));

    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "overwrite", "apiVersion": API_VERSION,
        "operation": {"type": "overwriteEdit", "sequenceId": ids(1),
                      "time": {"value": 0, "timescale": 1}, "placements": [placement]}
    }))?;
    assert!(matches!(
        request.into_command()?,
        Command::OverwriteEdit { split_ids, link_id: None, .. } if split_ids.is_empty()
    ));
    Ok(())
}

#[test]
fn converts_lift_and_extract_ranges() -> Result<(), Box<dyn std::error::Error>> {
    let ids = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    for (kind, extract) in [("liftRange", false), ("extractRange", true)] {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": kind, "apiVersion": API_VERSION,
            "operation": {"type": kind, "sequenceId": ids(1), "trackIds": [ids(2), ids(3)],
                          "start": {"value": 1, "timescale": 2},
                          "end": {"value": 3, "timescale": 1},
                          "splitIds": [{"clipId": ids(4), "newClipId": ids(5)}]}
        }))?;
        match request.into_command()? {
            Command::LiftRange {
                track_ids,
                start,
                split_ids,
                ..
            } if !extract => {
                assert_eq!(track_ids.len(), 2);
                assert_eq!(start, prism_timeline::RationalTime::new(1, 2)?);
                assert_eq!(split_ids[0].new_clip_id.as_uuid().to_string(), ids(5));
            }
            Command::ExtractRange { end, .. } if extract => {
                assert_eq!(end, prism_timeline::RationalTime::from_integer(3));
            }
            other => return Err(format!("{kind} converted to {other:?}").into()),
        }
    }
    Ok(())
}

#[test]
fn clipboard_payload_round_trips_through_paste_clips() -> Result<(), Box<dyn std::error::Error>> {
    use prism_commands::{ClipboardClip, ClipboardLink, ClipboardPayload, PasteMode};
    use prism_core::{ClipId, LinkId, MediaAssetId};
    use prism_project::{AnimatedProperty, ClipTransform, KeyframeInterpolation, TrackKind};
    let ids = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    let id = |n: u8| uuid::Uuid::parse_str(&ids(n));
    let key = prism_project::PropertyKeyframe {
        property: AnimatedProperty::Opacity,
        time: prism_timeline::RationalTime::new(1, 2)?,
        value: 0.5,
        interpolation: KeyframeInterpolation::EaseIn,
    };
    let payload = ClipboardPayload {
        luts: std::collections::BTreeMap::new(),
        version: prism_commands::CLIPBOARD_VERSION,
        clips: vec![ClipboardClip {
            speed: prism_project::NORMAL_SPEED,
            source_id: ClipId::from_uuid(id(3)?),
            effects: Vec::new(),
            audio_effects: Vec::new(),
            track_offset: 1,
            track_kind: TrackKind::Video,
            offset: prism_timeline::RationalTime::from_integer(2),
            media_id: MediaAssetId::from_uuid(id(4)?),
            source_start: prism_timeline::RationalTime::ZERO,
            source_duration: prism_timeline::RationalTime::from_integer(3),
            transform: ClipTransform::default(),
            keyframes: vec![key],
            fades: prism_project::ClipFades {
                fade_in: prism_timeline::RationalTime::new(1, 4)?,
                fade_out: prism_timeline::RationalTime::ZERO,
            },
            hold: Some(prism_timeline::RationalTime::new(1, 2)?),
            time_remap: None,
            blend_mode: prism_project::ClipBlendMode::Multiply,
            audio_type: None,
        }],
        links: vec![ClipboardLink {
            source_id: LinkId::from_uuid(id(7)?),
            clips: vec![ClipId::from_uuid(id(3)?)],
        }],
    };
    let wire = serde_json::to_value(crate::ClipboardPayloadDto::from(&payload))?;
    assert_eq!(wire["clips"][0]["trackKind"], "video");
    assert_eq!(
        wire["clips"][0]["hold"],
        serde_json::json!({"value": 1, "timescale": 2})
    );
    assert_eq!(wire["clips"][0]["fadeIn"]["timescale"], 4);
    assert!(
        wire["clips"][0].get("fadeOut").is_none(),
        "zero fades are omitted"
    );
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "paste", "apiVersion": API_VERSION,
        "operation": {"type": "pasteClips", "sequenceId": ids(1), "payload": wire,
                      "time": {"value": 5, "timescale": 1}, "baseTrackId": ids(2),
                      "mode": "overwrite",
                      "clipIds": [{"clipId": ids(3), "newClipId": ids(5)}],
                      "linkIds": [{"linkId": ids(7), "newLinkId": ids(8)}]}
    }))?;
    let Command::PasteClips {
        payload: decoded,
        mode,
        clip_ids,
        link_ids,
        split_ids,
        ..
    } = request.into_command()?
    else {
        return Err("pasteClips did not convert to PasteClips".into());
    };
    assert_eq!(decoded, payload);
    assert_eq!(mode, PasteMode::Overwrite);
    assert_eq!(clip_ids[0].new_clip_id.as_uuid(), id(5)?);
    assert_eq!(link_ids[0].new_link_id.as_uuid(), id(8)?);
    assert!(split_ids.is_empty());
    Ok(())
}

#[test]
fn converts_transition_operations() -> Result<(), Box<dyn std::error::Error>> {
    for operation in [
        serde_json::json!({"type":"addTransition","sequenceId":"00000000-0000-0000-0000-000000000001","id":"00000000-0000-0000-0000-000000000002","outgoingClip":"00000000-0000-0000-0000-000000000003","incomingClip":"00000000-0000-0000-0000-000000000004","duration":{"value":1,"timescale":2},"kind":"dissolve"}),
        serde_json::json!({"type":"deleteTransition","sequenceId":"00000000-0000-0000-0000-000000000001","transitionId":"00000000-0000-0000-0000-000000000002"}),
    ] {
        let request: Request = serde_json::from_value(
            serde_json::json!({"requestId":"transition","apiVersion":API_VERSION,"operation":operation}),
        )?;
        assert!(request.into_command().is_ok());
    }
    Ok(())
}

#[test]
fn worker_honors_limits_cancellation_and_dry_run() -> Result<(), Box<dyn std::error::Error>> {
    let request = serde_json::json!({
        "requestId": "worker-test", "apiVersion": API_VERSION,
        "expectedRevision": 0, "label": "Create sequence", "dryRun": true,
        "operations": [{"type":"createSequence","id":"00000000-0000-0000-0000-000000000001","name":"Main"}]
    });
    let payload = serde_json::to_vec(&request)?;
    let worker = ScriptWorker {
        limits: ExecutionLimits {
            max_operations: 1,
            max_payload_bytes: 4096,
        },
    };
    let mut project = Project::new("Worker");
    let cancelled = AtomicBool::new(false);
    let result = worker.execute_json(&mut project, &payload, &cancelled)?;
    assert!(result.dry_run);
    assert_eq!(result.event_count, 1);
    assert_eq!(project.revision(), 0);
    let stale_request = serde_json::json!({
        "requestId": "worker-stale", "apiVersion": API_VERSION,
        "expectedRevision": 1, "label": "Create sequence", "dryRun": true,
        "operations": [{"type":"createSequence","id":"00000000-0000-0000-0000-000000000002","name":"Other"}]
    });
    let stale_payload = serde_json::to_vec(&stale_request)?;
    assert!(matches!(
        worker.execute_json(&mut project, &stale_payload, &AtomicBool::new(false)),
        Err(ExecutionError::Command(message)) if message.contains("revision conflict")
    ));
    cancelled.store(true, std::sync::atomic::Ordering::Release);
    assert!(matches!(
        worker.execute_json(&mut project, &payload, &cancelled),
        Err(ExecutionError::Cancelled)
    ));
    let limited = ScriptWorker {
        limits: ExecutionLimits {
            max_operations: 0,
            max_payload_bytes: payload.len(),
        },
    };
    cancelled.store(false, std::sync::atomic::Ordering::Release);
    assert!(matches!(
        limited.execute_json(&mut project, &payload, &cancelled),
        Err(ExecutionError::TooManyOperations { limit: 0 })
    ));
    Ok(())
}

#[test]
fn rejects_zero_timescale_at_protocol_boundary() -> Result<(), Box<dyn std::error::Error>> {
    let json = format!(
        r#"{{
                "requestId":"req-3",
                "apiVersion":"{API_VERSION}",
                "operation":{{
                    "type":"moveClip",
                    "sequenceId":"00000000-0000-0000-0000-000000000001",
                    "trackId":"00000000-0000-0000-0000-000000000002",
                    "clipId":"00000000-0000-0000-0000-000000000003",
                    "timelineStart":{{"value":1,"timescale":0}}
                }}
            }}"#
    );
    let request: Request = serde_json::from_str(&json)?;
    assert!(matches!(
        request.into_command(),
        Err(ProtocolError::InvalidTimebase)
    ));
    Ok(())
}

#[cfg(unix)]
#[test]
fn external_runner_captures_output_and_enforces_cancellation()
-> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    let runner = ExternalScriptRunner::new(
        "/bin/sh",
        ProcessLimits {
            timeout: std::time::Duration::from_secs(2),
            max_output_bytes: 128,
        },
    );
    let cancelled = AtomicBool::new(false);
    let output = runner.run(
        PathBuf::from("-c").as_path(),
        &[PathBuf::from("printf prism")],
        &cancelled,
    )?;
    assert_eq!(output.stdout, b"prism");
    assert!(output.stderr.is_empty());

    cancelled.store(true, Ordering::Release);
    assert!(matches!(
        runner.run(
            PathBuf::from("-c").as_path(),
            &[PathBuf::from("printf never")],
            &cancelled,
        ),
        Err(ProcessError::Cancelled)
    ));
    Ok(())
}

#[cfg(unix)]
#[test]
fn external_runner_rejects_unbounded_output() {
    let runner = ExternalScriptRunner::new(
        "/bin/sh",
        ProcessLimits {
            timeout: std::time::Duration::from_secs(2),
            max_output_bytes: 4,
        },
    );
    let cancelled = AtomicBool::new(false);
    assert!(matches!(
        runner.run(
            std::path::Path::new("-c"),
            &[std::path::PathBuf::from("printf 12345")],
            &cancelled,
        ),
        Err(ProcessError::OutputTooLarge {
            limit: 4,
            stream: "stdout"
        })
    ));
}

#[test]
fn external_runner_denies_capability_before_spawn() {
    let runner = ExternalScriptRunner::new("/path/that/does/not/exist", ProcessLimits::default());
    let cancelled = AtomicBool::new(false);
    assert!(matches!(
        runner.run_authorized(
            std::path::Path::new("script.py"),
            &[],
            &[],
            &[RecipePermission::NetworkAccess],
            &[],
            &cancelled,
        ),
        Err(ProcessError::PermissionDenied {
            permission: RecipePermission::NetworkAccess
        })
    ));
}

#[cfg(unix)]
#[test]
fn typescript_compiler_uses_explicit_output_directory() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("prism-ts-{}", Uuid::new_v4()));
    std::fs::create_dir(&root)?;
    let compiler_path = root.join("tsc");
    let source = root.join("main.ts");
    let output = root.join("out");
    std::fs::write(
        &compiler_path,
        "#!/bin/sh\nout=''\nsrc=''\nprevious=''\nfor arg in \"$@\"; do if [ \"$previous\" = \"--outDir\" ]; then out=\"$arg\"; fi; src=\"$arg\"; previous=\"$arg\"; done\nbase=$(basename \"$src\" .ts)\nprintf '%s' 'console.log(\"compiled\")' > \"$out/$base.js\"\nprintf '%s' '{\"version\":3}' > \"$out/$base.js.map\"\n",
    )?;
    std::fs::set_permissions(&compiler_path, std::fs::Permissions::from_mode(0o755))?;
    std::fs::write(&source, "const value: number = 1;\n")?;
    let compiled_path = TypeScriptCompiler::new(&compiler_path, ProcessLimits::default()).compile(
        &source,
        &output,
        &[],
        &[],
        &AtomicBool::new(false),
    )?;
    assert_eq!(compiled_path, output.join("main.js"));
    assert!(compiled_path.is_file());
    let (compiled_path, source_map) = TypeScriptCompiler::new(
        &compiler_path,
        ProcessLimits::default(),
    )
    .compile_with_source_map(&source, &output, &[], &[], &AtomicBool::new(false))?;
    assert_eq!(compiled_path, output.join("main.js"));
    assert_eq!(source_map, output.join("main.js.map"));
    assert!(source_map.is_file());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn checked_in_transaction_example_matches_protocol() -> Result<(), Box<dyn std::error::Error>> {
    let request: TransactionRequest = serde_json::from_str(include_str!(
        "../../../examples/script-transaction-dry-run.json"
    ))?;
    let transaction = request.into_transaction()?;
    assert_eq!(transaction.expected_revision, 1);
    assert!(transaction.dry_run);
    assert_eq!(transaction.commands.len(), 1);
    Ok(())
}

#[test]
fn recipe_request_becomes_a_validated_execution_plan() -> Result<(), Box<dyn std::error::Error>> {
    let request: RecipeRequest = serde_json::from_value(serde_json::json!({
        "manifest": {
            "id": "prism.example.recipe",
            "version": "1.0.0",
            "apiVersion": 1,
            "language": "typescript",
            "entry": "main.ts",
            "permissions": ["project.read"],
            "parameters": {
                "clipCount": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 20,
                    "default": 5
                }
            }
        },
        "inputs": {"clipCount": 3}
    }))?;
    let plan = request.into_execution_plan()?;
    assert_eq!(plan.manifest.id, "prism.example.recipe");
    assert_eq!(plan.inputs["clipCount"], serde_json::json!(3));
    let authorized_request = RecipeRequest {
        manifest: plan.manifest.clone(),
        inputs: plan.inputs.clone(),
    };
    assert!(matches!(
        authorized_request.authorize_and_plan(&[]),
        Err(ProtocolError::InvalidRecipe(_))
    ));
    let authorized_request = RecipeRequest {
        manifest: plan.manifest,
        inputs: plan.inputs,
    };
    assert!(
        authorized_request
            .authorize_and_plan(&[RecipePermission::ProjectRead])
            .is_ok()
    );
    Ok(())
}

#[test]
fn recipe_execution_plan_materializes_declared_defaults() -> Result<(), Box<dyn std::error::Error>>
{
    let request: RecipeRequest = serde_json::from_value(serde_json::json!({
        "manifest": {
            "id": "prism.example.defaults",
            "version": "1.0.0",
            "apiVersion": 1,
            "language": "python",
            "entry": "main.py",
            "permissions": [],
            "parameters": {
                "clipCount": {
                    "type": "integer",
                    "minimum": 1,
                    "default": 5
                },
                "label": {
                    "type": "string",
                    "default": "Review"
                }
            }
        },
        "inputs": {}
    }))?;
    let plan = request.into_execution_plan()?;
    assert_eq!(plan.inputs["clipCount"], serde_json::json!(5));
    assert_eq!(plan.inputs["label"], serde_json::json!("Review"));
    Ok(())
}

#[test]
fn invalid_recipe_inputs_are_rejected_before_planning() -> Result<(), Box<dyn std::error::Error>> {
    let request: RecipeRequest = serde_json::from_value(serde_json::json!({
        "manifest": {
            "id": "prism.example.recipe",
            "version": "1.0.0",
            "apiVersion": 1,
            "language": "python",
            "entry": "main.py",
            "permissions": [],
            "parameters": {}
        },
        "inputs": {"unexpected": true}
    }))?;
    assert!(matches!(
        request.into_execution_plan(),
        Err(ProtocolError::InvalidRecipe(_))
    ));
    Ok(())
}

#[test]
fn permission_reviews_normalize_and_reject_undeclared_grants()
-> Result<(), Box<dyn std::error::Error>> {
    let review = PermissionGrantSet {
        requested: vec![
            RecipePermission::ProjectWrite,
            RecipePermission::ProjectRead,
            RecipePermission::ProjectWrite,
        ],
        granted: vec![RecipePermission::ProjectRead],
    }
    .normalize()?;
    assert_eq!(
        review.requested,
        vec![
            RecipePermission::ProjectRead,
            RecipePermission::ProjectWrite
        ]
    );
    assert_eq!(review.granted, vec![RecipePermission::ProjectRead]);

    assert_eq!(
        PermissionGrantSet {
            requested: vec![RecipePermission::ProjectRead],
            granted: vec![RecipePermission::NetworkAccess],
        }
        .normalize(),
        Err(PermissionGrantError::UndeclaredGrant {
            permission: RecipePermission::NetworkAccess
        })
    );
    Ok(())
}

#[test]
fn runtime_bundle_resolves_only_contained_existing_components()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("prism-runtime-bundle-{}", Uuid::new_v4()));
    std::fs::create_dir_all(root.join("bin"))?;
    std::fs::write(root.join("bin/python"), b"runtime")?;
    let bundle = RuntimeBundleManifest {
        api_version: 1,
        version: "1.0.0".to_owned(),
        python: Some("bin/python".into()),
        node: None,
        typescript_compiler: None,
    }
    .resolve(&root)?;
    assert_eq!(bundle.python, Some(root.join("bin/python")));

    let unsafe_manifest = RuntimeBundleManifest {
        api_version: 1,
        version: "1.0.0".to_owned(),
        python: Some("../python".into()),
        node: None,
        typescript_compiler: None,
    };
    assert!(matches!(
        unsafe_manifest.resolve(&root),
        Err(RuntimeBundleError::UnsafePath(_))
    ));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn transaction_debugger_steps_between_validated_breakpoints()
-> Result<(), Box<dyn std::error::Error>> {
    let project = Project::new("Debug");
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "debug-session",
        "apiVersion": "1",
        "expectedRevision": 0,
        "label": "Debug plan",
        "dryRun": true,
        "operations": [
            {
                "type": "createSequence",
                "id": "11111111-1111-4111-8111-111111111111",
                "name": "One"
            },
            {
                "type": "createSequence",
                "id": "22222222-2222-4222-8222-222222222222",
                "name": "Two"
            }
        ]
    }))?;
    let mut debugger = TransactionDebugger::start(&project, request, &[1])?;
    assert_eq!(debugger.snapshot().current.map(|step| step.index), Some(0));
    let paused = debugger.continue_to_breakpoint();
    assert_eq!(paused.current.map(|step| step.index), Some(1));
    assert!(!paused.complete);
    assert!(debugger.step().complete);
    assert_eq!(project.revision(), 0);
    Ok(())
}

#[test]
fn set_clip_speed_runs_through_the_engine_and_shows_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "speed",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Half speed",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": {"value": 0, "timescale": 1}, "sourceStart": {"value": 0, "timescale": 1},
             "sourceDuration": {"value": 3, "timescale": 1}},
            {"type": "setClipSpeed", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "speed": {"value": 1, "timescale": 2}}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol speed");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let clip = &snapshot["sequences"][0]["tracks"][0]["clips"][0];
    assert_eq!(
        clip["speed"],
        serde_json::json!({"value": 1, "timescale": 2})
    );
    assert_eq!(
        clip["sourceDuration"],
        serde_json::json!({"value": 3, "timescale": 1})
    );

    // Outside 1/10 to 10 the engine refuses the change.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "too-fast", "apiVersion": API_VERSION,
        "operation": {"type": "setClipSpeed", "sequenceId": sequence, "trackId": track,
                      "clipId": "00000000-0000-0000-0000-000000000004",
                      "speed": {"value": 11, "timescale": 1}}
    }))?;
    assert!(
        CommandEngine::execute_transaction(&mut project, "Too fast", vec![request.into_command()?])
            .is_err()
    );
    Ok(())
}

#[test]
fn sync_lock_and_ripple_delete_clips_run_through_the_engine()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let (host, guest) = (
        "00000000-0000-0000-0000-000000000002",
        "00000000-0000-0000-0000-000000000005",
    );
    let media = "00000000-0000-0000-0000-000000000003";
    let (cut, kept) = (
        "00000000-0000-0000-0000-000000000004",
        "00000000-0000-0000-0000-000000000006",
    );
    let time = |seconds: i64| serde_json::json!({"value": seconds, "timescale": 1});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "sync",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Cut the host only",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.wav"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": host, "kind": "audio"},
            {"type": "createTrack", "sequenceId": sequence, "id": guest, "kind": "audio"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": host, "id": cut, "mediaId": media,
             "timelineStart": time(0), "sourceStart": time(0), "sourceDuration": time(2)},
            {"type": "insertClip", "sequenceId": sequence, "trackId": guest, "id": kept, "mediaId": media,
             "timelineStart": time(1), "sourceStart": time(0), "sourceDuration": time(2)},
            {"type": "setTrackSyncLock", "sequenceId": sequence, "trackId": guest, "syncLocked": false},
            {"type": "rippleDeleteClips", "sequenceId": sequence,
             "clips": [{"trackId": host, "clipId": cut}]}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol sync-lock");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let tracks = &snapshot["sequences"][0]["tracks"];
    assert_eq!(tracks[0]["syncLocked"], true);
    assert_eq!(tracks[1]["syncLocked"], false);
    assert_eq!(tracks[0]["clips"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        tracks[1]["clips"][0]["timelineStart"],
        time(1),
        "not synced"
    );
    Ok(())
}

#[test]
fn clip_markers_run_through_the_engine_and_show_on_their_media()
-> Result<(), Box<dyn std::error::Error>> {
    let media = "00000000-0000-0000-0000-000000000003";
    let marker = "00000000-0000-0000-0000-000000000009";
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "markers",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Mark a laugh",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "interview.mp4"},
            {"type": "addClipMarker", "id": marker, "mediaId": media,
             "time": {"value": 3, "timescale": 2}, "label": "Laugh"},
            {"type": "renameClipMarker", "markerId": marker, "label": "Big laugh"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol clip markers");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["media"][0]["markers"],
        serde_json::json!([{"id": marker, "time": {"value": 3, "timescale": 2}, "label": "Big laugh", "color": "amber"}])
    );
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "delete", "apiVersion": API_VERSION,
        "operation": {"type": "deleteClipMarker", "markerId": marker}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Delete", vec![request.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(snapshot["media"][0]["markers"], serde_json::json!([]));
    Ok(())
}

#[test]
fn set_clip_source_points_a_clip_at_other_media() -> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let (forwards, backwards) = (
        "00000000-0000-0000-0000-000000000003",
        "00000000-0000-0000-0000-000000000005",
    );
    let clip = "00000000-0000-0000-0000-000000000004";
    let time = |value: i64| serde_json::json!({"value": value, "timescale": 1});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "source",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Reverse",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": forwards, "sourcePath": "take.mp4"},
            {"type": "importMedia", "id": backwards, "sourcePath": "take-reversed.mov"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": forwards,
             "timelineStart": time(0), "sourceStart": time(1), "sourceDuration": time(2)},
            {"type": "setClipSource", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "mediaId": backwards, "sourceStart": time(7)}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol source");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let placed = &snapshot["sequences"][0]["tracks"][0]["clips"][0];
    assert_eq!(placed["mediaId"], backwards);
    assert_eq!(placed["sourceStart"], time(7));
    assert_eq!(placed["sourceDuration"], time(2), "length kept");
    Ok(())
}

#[test]
fn captions_run_through_the_engine_and_show_in_the_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let (first, second) = (
        "00000000-0000-0000-0000-000000000011",
        "00000000-0000-0000-0000-000000000012",
    );
    let time = |value: i64| serde_json::json!({"value": value, "timescale": 1});
    let caption = |id: &str, start: i64, text: &str| serde_json::json!({"id": id, "start": time(start), "duration": time(1), "text": text});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "captions",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Caption",
        "dryRun": false,
        "operations": [
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "replaceCaptions", "sequenceId": sequence,
             "captions": [caption(second, 3, "Later"), caption(first, 1, "First")]},
            {"type": "updateCaption", "sequenceId": sequence, "caption": caption(first, 1, "Hello")},
            {"type": "deleteCaption", "sequenceId": sequence, "captionId": second}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol captions");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["captions"],
        serde_json::json!([caption(first, 1, "Hello")])
    );

    // An overlapping caption is refused.
    let request: Request = serde_json::from_value(serde_json::json!({
        "requestId": "overlap", "apiVersion": API_VERSION,
        "operation": {"type": "addCaption", "sequenceId": sequence,
                      "caption": caption("00000000-0000-0000-0000-000000000013", 1, "Clash")}
    }))?;
    assert!(
        CommandEngine::execute_transaction(&mut project, "Clash", vec![request.into_command()?])
            .is_err()
    );
    Ok(())
}

#[test]
fn set_clip_effects_round_trips_through_the_engine_snapshot_and_clipboard()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let track = "00000000-0000-0000-0000-000000000002";
    let media = "00000000-0000-0000-0000-000000000003";
    let clip = "00000000-0000-0000-0000-000000000004";
    let time = |value: i64| serde_json::json!({"value": value, "timescale": 1});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "effects",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Effects",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "createTrack", "sequenceId": sequence, "id": track, "kind": "video"},
            {"type": "insertClip", "sequenceId": sequence, "trackId": track, "id": clip, "mediaId": media,
             "timelineStart": time(0), "sourceStart": time(0), "sourceDuration": time(3)},
            {"type": "setClipEffects", "sequenceId": sequence, "trackId": track, "clipId": clip,
             "effects": [
                 {"type": "basicColor", "exposure": 0.5, "saturation": -1.0},
                 {"type": "gaussianBlur", "radius": 12.0, "enabled": false},
                 {"type": "blackAndWhite"}
             ]}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol effects");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]["effects"],
        serde_json::json!([
            {"enabled": true, "type": "basicColor", "exposure": 0.5, "contrast": 0.0,
             "saturation": -1.0, "temperature": 0.0, "tint": 0.0},
            {"enabled": false, "type": "gaussianBlur", "radius": 12.0},
            {"enabled": true, "type": "blackAndWhite"}
        ])
    );

    // Copied clips carry their effects through the clipboard protocol.
    let clip_id = project
        .sequences
        .values()
        .next()
        .ok_or("no sequence")?
        .tracks[0]
        .clips[0]
        .id;
    let payload = prism_commands::copy_clips(
        &project,
        prism_core::SequenceId::from_uuid(sequence.parse()?),
        &[prism_commands::ClipRef {
            track_id: prism_core::TrackId::from_uuid(track.parse()?),
            clip_id,
        }],
    )?;
    let wire = serde_json::to_value(super::ClipboardPayloadDto::from(&payload))?;
    assert_eq!(
        wire["clips"][0]["effects"][2],
        serde_json::json!({"enabled": true, "type": "blackAndWhite"})
    );
    let back: super::ClipboardPayloadDto = serde_json::from_value(wire)?;
    assert_eq!(
        prism_commands::ClipboardPayload::try_from(back)?.clips[0].effects,
        project.clip_effects(clip_id)
    );

    // Out-of-range settings and unknown effects are refused; [] removes all.
    let refused: Request = serde_json::from_value(serde_json::json!({
        "requestId": "bad", "apiVersion": API_VERSION,
        "operation": {"type": "setClipEffects", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "effects": [{"type": "vignette", "amount": 2.0}]}
    }))?;
    assert!(
        CommandEngine::execute_transaction(&mut project, "Bad", vec![refused.into_command()?])
            .is_err()
    );
    assert!(
        serde_json::from_value::<Request>(serde_json::json!({
            "requestId": "unknown", "apiVersion": API_VERSION,
            "operation": {"type": "setClipEffects", "sequenceId": sequence, "trackId": track,
                          "clipId": clip, "effects": [{"type": "glow"}]}
        }))
        .is_err()
    );
    let clear: Request = serde_json::from_value(serde_json::json!({
        "requestId": "clear", "apiVersion": API_VERSION,
        "operation": {"type": "setClipEffects", "sequenceId": sequence, "trackId": track,
                      "clipId": clip, "effects": []}
    }))?;
    CommandEngine::execute_transaction(&mut project, "Clear", vec![clear.into_command()?])?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert!(
        snapshot["sequences"][0]["tracks"][0]["clips"][0]
            .get("effects")
            .is_none()
    );
    Ok(())
}

#[test]
fn colour_wheels_and_curves_fill_in_neutral_defaults_and_round_trip()
-> Result<(), Box<dyn std::error::Error>> {
    use super::VideoEffectDto;
    let straight = serde_json::json!([0.0, 0.25, 0.5, 0.75, 1.0]);
    for (sent, expected) in [
        (
            serde_json::json!({"type": "colorWheels", "shadows": {"hue": 240.0, "amount": 0.25}}),
            serde_json::json!({"enabled": true, "type": "colorWheels",
                "shadows": {"hue": 240.0, "amount": 0.25},
                "midtones": {"hue": 0.0, "amount": 0.0},
                "highlights": {"hue": 0.0, "amount": 0.0}}),
        ),
        (
            serde_json::json!({"type": "curves", "master": [0.0, 0.125, 0.5, 0.875, 1.0]}),
            serde_json::json!({"enabled": true, "type": "curves",
                "master": [0.0, 0.125, 0.5, 0.875, 1.0],
                "red": straight, "green": straight, "blue": straight}),
        ),
    ] {
        let effect: VideoEffectDto = serde_json::from_value(sent)?;
        let effect = prism_project::VideoEffect::from(effect);
        assert!(effect.kind.is_valid());
        assert_eq!(
            serde_json::to_value(VideoEffectDto::from(effect))?,
            expected
        );
    }
    // A LUT is listed and used in one transaction; the snapshot lists it.
    let lut = "00000000-0000-0000-0000-0000000000aa";
    let add: Request = serde_json::from_value(serde_json::json!({
        "requestId": "lut", "apiVersion": API_VERSION,
        "operation": {"type": "addLut", "id": lut, "sourcePath": "/looks/film.cube"}
    }))?;
    assert!(matches!(
        add.into_command()?,
        prism_commands::Command::AddLut { .. }
    ));
    let effect: VideoEffectDto =
        serde_json::from_value(serde_json::json!({"type": "lut", "lutId": lut}))?;
    assert_eq!(
        serde_json::to_value(effect)?,
        serde_json::json!({"enabled": true, "type": "lut", "lutId": lut, "intensity": 1.0})
    );
    let too_strong: VideoEffectDto = serde_json::from_value(
        serde_json::json!({"type": "colorWheels", "midtones": {"hue": 10.0, "amount": 1.5}}),
    )?;
    assert!(!prism_project::VideoEffect::from(too_strong).kind.is_valid());
    Ok(())
}

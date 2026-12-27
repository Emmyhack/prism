//! Engine round trips for clip markers, source points, captions, clip
//! effects and colour grades.

use super::{API_VERSION, Request, TransactionRequest};
use prism_commands::CommandEngine;
use prism_project::Project;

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
    let caption = |id: &str, start: i64, text: &str| serde_json::json!({"id": id, "start": time(start), "duration": time(1), "text": text, "style": null});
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
            {"type": "updateCaption", "sequenceId": sequence,
             "caption": {"id": first, "start": time(1), "duration": time(1), "text": "Hello",
                         "style": {"placement": "top"}}},
            {"type": "deleteCaption", "sequenceId": sequence, "captionId": second}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol captions");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    let mut shown = snapshot["sequences"][0]["captions"].clone();
    // The caption's own style: settings left out take Standard's.
    let style = shown[0]["style"].take();
    assert_eq!(style["placement"], "top");
    assert_eq!(
        style["size"],
        serde_json::json!(prism_project::CaptionStyle::STANDARD.size)
    );
    assert_eq!(shown, serde_json::json!([caption(first, 1, "Hello")]));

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
    caption_tracks_run_through_the_engine(&mut project, sequence)
}

/// Caption tracks: add, fill, rename, show with, choose and delete, and the
/// snapshot's view of them.
fn caption_tracks_run_through_the_engine(
    project: &mut Project,
    sequence: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let time = |value: i64| serde_json::json!({"value": value, "timescale": 1});
    let hola = serde_json::json!({"id": "00000000-0000-0000-0000-000000000021",
        "start": time(1), "duration": time(1), "text": "Hola", "style": null});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "tracks", "apiVersion": API_VERSION, "expectedRevision": project.revision(),
        "label": "Tracks", "dryRun": false,
        "operations": [
            {"type": "addCaptionTrack", "sequenceId": sequence, "name": "Spanish"},
            {"type": "selectCaptionTrack", "sequenceId": sequence, "index": 0},
            {"type": "replaceTrackCaptions", "sequenceId": sequence, "index": 1, "captions": [hola]},
            {"type": "renameCaptionTrack", "sequenceId": sequence, "index": 1, "name": "Español"},
            {"type": "showCaptionTrackWith", "sequenceId": sequence, "index": 1},
            {"type": "setCaptionTrackLanguage", "sequenceId": sequence, "index": 1, "language": "spa"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    CommandEngine::execute_transaction(project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&*project))?;
    let main = &snapshot["sequences"][0];
    assert_eq!(main["activeCaptionTrack"], 0);
    assert_eq!(main["captionTrackShownWith"], 1);
    assert_eq!(main["captionTracks"][0]["name"], "Captions");
    assert_eq!(main["captionTracks"][0]["captions"], main["captions"]);
    assert_eq!(main["captionTracks"][1]["name"], "Español");
    assert_eq!(main["captionTracks"][1]["language"], "spa");
    assert!(main["captionTracks"][0]["language"].is_null());
    assert_eq!(
        main["captionTracks"][1]["captions"],
        serde_json::json!([hola])
    );

    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "tracks-2", "apiVersion": API_VERSION, "expectedRevision": project.revision(),
        "label": "Tracks", "dryRun": false,
        "operations": [
            {"type": "showCaptionTrackWith", "sequenceId": sequence, "index": null},
            {"type": "deleteCaptionTrack", "sequenceId": sequence, "index": 0}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    CommandEngine::execute_transaction(project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&*project))?;
    let main = &snapshot["sequences"][0];
    assert_eq!(main["captionTracks"].as_array().map(Vec::len), Some(1));
    assert_eq!(main["captions"], serde_json::json!([hola]));
    assert!(main["captionTrackShownWith"].is_null());
    caption_styles_run_through_the_engine(project, sequence)
}

/// Caption styles: a partial sequence style takes Standard's other
/// settings, a track gets its own, and unknown settings are refused.
fn caption_styles_run_through_the_engine(
    project: &mut Project,
    sequence: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let request = |revision: u64,
                   operations: serde_json::Value|
     -> Result<TransactionRequest, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "requestId": "styles", "apiVersion": API_VERSION,
            "expectedRevision": revision, "label": "Styles", "dryRun": false,
            "operations": operations
        }))
    };
    let transaction = request(project.revision(), serde_json::json!([
        {"type": "setCaptionStyle", "sequenceId": sequence,
            "style": {"size": 0.06, "placement": "top", "background": null,
                "font": "JetBrains Mono"}},
        {"type": "addCaptionTrack", "sequenceId": sequence, "name": "Second"},
        {"type": "setCaptionTrackStyle", "sequenceId": sequence, "index": 1,
            "style": {"italic": true, "outline": {"color": {"red": 0, "green": 0, "blue": 0, "alpha": 1}, "width": 0.1}}}
    ]))?
    .into_transaction()?;
    CommandEngine::execute_transaction(project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&*project))?;
    let main = &snapshot["sequences"][0];
    let style = &main["captionStyle"];
    assert_eq!(style["placement"], "top");
    assert!(style["background"].is_null());
    assert_eq!(style["bold"], true, "Standard's other settings");
    assert_eq!(style["font"], "JetBrains Mono");
    assert_eq!(
        project
            .caption_style(prism_core::SequenceId::from_uuid(sequence.parse()?))
            .map(|style| style.font),
        Some(prism_project::FontFamily::JetBrainsMono)
    );
    assert_eq!(main["captionTracks"][1]["style"]["font"], "Inter");
    assert!(main["captionTracks"][0]["style"].is_null());
    assert_eq!(main["captionTracks"][1]["style"]["italic"], true);
    assert!(
        (main["captionTracks"][1]["style"]["outline"]["width"]
            .as_f64()
            .unwrap_or(0.0)
            - 0.1)
            .abs()
            < 1e-6
    );

    assert!(
        request(
            project.revision(),
            serde_json::json!([{"type": "setCaptionStyle", "sequenceId": sequence,
            "style": {"font": "Arial"}}])
        )
        .is_err(),
        "packaged fonts only"
    );
    assert!(
        request(
            project.revision(),
            serde_json::json!([{"type": "setCaptionStyle", "sequenceId": sequence,
            "style": {"typeface": "Inter"}}])
        )
        .is_err(),
        "unknown style settings are refused"
    );
    let too_big = request(
        project.revision(),
        serde_json::json!([{"type": "setCaptionStyle",
        "sequenceId": sequence, "style": {"size": 0.5}}]),
    )?
    .into_transaction()?;
    assert!(CommandEngine::execute_transaction(project, too_big.label, too_big.commands).is_err());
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

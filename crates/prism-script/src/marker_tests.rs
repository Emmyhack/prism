//! Marker colours through the protocol: `setMarkerColor` for sequence and
//! clip markers, and colours in project snapshots.

use super::{API_VERSION, TransactionRequest};
use prism_commands::CommandEngine;
use prism_project::Project;

#[test]
fn set_marker_color_colours_both_kinds_and_snapshots_report_it()
-> Result<(), Box<dyn std::error::Error>> {
    let sequence = "00000000-0000-0000-0000-000000000001";
    let media = "00000000-0000-0000-0000-000000000003";
    let (marker, clip_marker) = (
        "00000000-0000-0000-0000-000000000005",
        "00000000-0000-0000-0000-000000000006",
    );
    let time = |value: i64| serde_json::json!({"value": value, "timescale": 1});
    let request: TransactionRequest = serde_json::from_value(serde_json::json!({
        "requestId": "colours",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Colours",
        "dryRun": false,
        "operations": [
            {"type": "importMedia", "id": media, "sourcePath": "source.mp4"},
            {"type": "createSequence", "id": sequence, "name": "Main"},
            {"type": "addMarker", "sequenceId": sequence, "id": marker, "time": time(1), "label": "Intro"},
            {"type": "addClipMarker", "id": clip_marker, "mediaId": media, "time": time(2), "label": "Laugh"},
            {"type": "setMarkerColor", "markerId": marker, "color": "green"},
            {"type": "setMarkerColor", "markerId": clip_marker, "color": "cyan"},
            {"type": "setMarkerDuration", "markerId": marker, "duration": time(2)},
            {"type": "setMarkerDuration", "markerId": clip_marker, "duration": time(3)},
            {"type": "setMarkerComment", "markerId": marker, "comment": "Start here"},
            {"type": "setMarkerComment", "markerId": clip_marker, "comment": "Use this take"}
        ]
    }))?;
    let transaction = request.into_transaction()?;
    let mut project = Project::new("Protocol colours");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let snapshot = serde_json::to_value(super::ProjectSnapshotDto::from(&project))?;
    assert_eq!(snapshot["sequences"][0]["markers"][0]["color"], "green");
    assert_eq!(snapshot["media"][0]["markers"][0]["color"], "cyan");

    assert_eq!(snapshot["sequences"][0]["markers"][0]["duration"], time(2));
    assert_eq!(snapshot["media"][0]["markers"][0]["duration"], time(3));

    assert_eq!(
        snapshot["sequences"][0]["markers"][0]["comment"],
        "Start here"
    );
    assert_eq!(
        snapshot["media"][0]["markers"][0]["comment"],
        "Use this take"
    );

    // Unknown colour names are refused when the request is read.
    let bad = serde_json::from_value::<TransactionRequest>(serde_json::json!({
        "requestId": "bad",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Bad",
        "dryRun": false,
        "operations": [{"type": "setMarkerColor", "markerId": marker, "color": "orange"}]
    }));
    assert!(bad.is_err());
    Ok(())
}

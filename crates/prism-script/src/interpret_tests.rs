//! Interpret Footage through the protocol: `setMediaFieldOrder` (#652) and
//! `setMediaPixelAspect` (#656), and the names each refuses.

use super::{API_VERSION, TransactionRequest};
use prism_commands::CommandEngine;
use prism_core::MediaAssetId;
use prism_project::{MediaFieldOrder, MediaPixelAspect, Project};

const MEDIA: &str = "00000000-0000-0000-0000-000000000003";

fn request(operations: &serde_json::Value) -> Result<TransactionRequest, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "requestId": "interpret",
        "apiVersion": API_VERSION,
        "expectedRevision": 0,
        "label": "Interpret",
        "dryRun": false,
        "operations": operations,
    }))
}

#[test]
fn scripts_interpret_field_order_and_pixel_aspect() -> Result<(), Box<dyn std::error::Error>> {
    let transaction = request(&serde_json::json!([
        {"type": "importMedia", "id": MEDIA, "sourcePath": "hdv.m2t"},
        {"type": "setMediaFieldOrder", "mediaId": MEDIA, "fieldOrder": "upper"},
        {"type": "setMediaPixelAspect", "mediaId": MEDIA, "pixelAspect": "4/3"}
    ]))?
    .into_transaction()?;
    let mut project = Project::new("Protocol interpret");
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    let media = MediaAssetId::from_uuid(MEDIA.parse()?);
    assert_eq!(
        project.media_field_order(media),
        Some(MediaFieldOrder::UpperFirst)
    );
    assert_eq!(
        project.media_pixel_aspect(media),
        MediaPixelAspect::new(4, 3)
    );

    // Absent returns each to the file's own.
    let transaction = request(&serde_json::json!([
        {"type": "setMediaFieldOrder", "mediaId": MEDIA},
        {"type": "setMediaPixelAspect", "mediaId": MEDIA}
    ]))?
    .into_transaction()?;
    CommandEngine::execute_transaction(&mut project, transaction.label, transaction.commands)?;
    assert_eq!(project.media_field_order(media), None);
    assert_eq!(project.media_pixel_aspect(media), None);

    // Names that are not orders or num/den aspects are refused.
    for bad in [
        serde_json::json!({"type": "setMediaFieldOrder", "mediaId": MEDIA, "fieldOrder": "sideways"}),
        serde_json::json!({"type": "setMediaPixelAspect", "mediaId": MEDIA, "pixelAspect": "wide"}),
        serde_json::json!({"type": "setMediaPixelAspect", "mediaId": MEDIA, "pixelAspect": "9/1"}),
    ] {
        assert!(
            request(&serde_json::json!([bad]))?
                .into_transaction()
                .is_err(),
            "{bad}"
        );
    }
    Ok(())
}

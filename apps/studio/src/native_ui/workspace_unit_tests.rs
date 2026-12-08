//! Small workspace tests: proxy versions, inspector parsers, export
//! presets and thumbnail caching.

use super::{
    BROWSER_THUMBNAIL_VARIANT, MediaArtifactKind, MediaArtifactWorker, MediaCatalogEntry,
    MediaItemKind, PreviewWorker, fingerprint, next_proxy_version,
};
use prism_cache::CacheLayout;
use prism_timeline::RationalTime;

#[test]
fn proxy_versions_never_overwrite_existing_media() -> Result<(), Box<dyn std::error::Error>> {
    let directory =
        std::env::temp_dir().join(format!("prism-proxy-version-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let base = directory.join("interview.proxy.mp4");
    let version_two = directory.join("interview.proxy.v2.mp4");
    std::fs::write(&base, b"original proxy")?;
    std::fs::write(&version_two, b"second proxy")?;
    assert_eq!(
        next_proxy_version(&base)?,
        directory.join("interview.proxy.v3.mp4")
    );
    assert_eq!(
        next_proxy_version(&version_two)?,
        directory.join("interview.proxy.v3.mp4")
    );
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn inspector_timing_parser_is_exact_and_rejects_invalid_values()
-> Result<(), Box<dyn std::error::Error>> {
    use super::parse_timing;
    assert_eq!(parse_timing("1.25")?, RationalTime::new(5, 4)?);
    assert_eq!(
        parse_timing(" 1001/30000 ")?,
        RationalTime::new(1001, 30000)?
    );
    assert_eq!(parse_timing(".5")?, RationalTime::new(1, 2)?);
    for input in [
        "-1",
        "-0.5",
        "NaN",
        "inf",
        "1/0",
        "0.1234567",
        "1..2",
        "9223372036854775807.9",
        "",
    ] {
        assert!(parse_timing(input).is_err(), "accepted {input}");
    }
    Ok(())
}

#[test]
fn title_inspector_color_parser_is_exact_and_rejects_invalid_values()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{format_title_color, parse_positive_title_float, parse_title_color};
    let color = parse_title_color("#33CCFF80")?;
    assert_eq!(format_title_color(color), "#33CCFF80");
    assert_eq!(
        format_title_color(parse_title_color("ffffffff")?),
        "#FFFFFFFF"
    );
    for input in ["#FFF", "#GG0000FF", "#001122", "", "#0011223344"] {
        assert!(parse_title_color(input).is_err(), "accepted {input}");
    }
    assert!((parse_positive_title_float("64", "Size")? - 64.0).abs() < f32::EPSILON);
    for input in ["0", "-1", "NaN", "inf", ""] {
        assert!(
            parse_positive_title_float(input, "Size").is_err(),
            "accepted {input}"
        );
    }
    Ok(())
}
#[test]
fn export_preset_selection_uses_the_typed_encoder_settings()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(super::export_preset(0)?.settings().0, 1920);
    assert_eq!(super::export_preset(1)?.settings().0, 3840);
    assert_eq!(super::export_preset(1)?.settings().3, 35_000);
    assert_eq!(super::export_preset(2)?.settings().1, 1920);
    assert_eq!(super::export_preset(3)?.settings().0, 1080);
    assert!(super::export_preset(-1).is_err());
    assert!(super::export_preset(4).is_err());
    Ok(())
}

#[test]
fn thumbnail_preview_reuses_cache_before_decoding_source() -> Result<(), Box<dyn std::error::Error>>
{
    let root =
        std::env::temp_dir().join(format!("prism-studio-thumbnail-hit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let source = root.join("not-a-video.mov");
    std::fs::write(&source, b"fingerprinted but intentionally not a video")?;
    let cache_root = root.join("cache");
    let fingerprint = fingerprint(&source)?;
    let entry = MediaCatalogEntry {
        path: source.clone(),
        kind: MediaItemKind::Video,
        metadata: None,
        fingerprint: Some(fingerprint),
        offline: false,
        diagnostic: None,
    };
    let artifacts = MediaArtifactWorker::spawn(&cache_root, 1);
    let frame = prism_media::DecodedVideoFrame {
        width: 1,
        height: 1,
        rgba: vec![12, 34, 56, 255],
    };
    artifacts.schedule_thumbnail_variant(&entry, &frame, 1, 1, BROWSER_THUMBNAIL_VARIANT)?;
    artifacts
        .result_timeout(std::time::Duration::from_secs(1))?
        .result?;

    let preview = PreviewWorker::with_thumbnails(true);
    preview.request_thumbnail(source.clone(), Some(cache_root.clone()));
    let started = std::time::Instant::now();
    let result = loop {
        if let Some(result) = preview.poll_decoded() {
            break result;
        }
        if started.elapsed() >= std::time::Duration::from_secs(1) {
            return Err("cached thumbnail timed out".into());
        }
        std::thread::yield_now();
    }?;
    assert_eq!(result.0, frame);
    assert!(result.3);

    let key = MediaArtifactWorker::thumbnail_variant_key(&entry, BROWSER_THUMBNAIL_VARIANT);
    let layout = CacheLayout::new(&cache_root);
    let artifact_path = layout
        .lookup(key, MediaArtifactKind::Thumbnail.extension())?
        .ok_or("cached thumbnail missing")?;
    std::fs::write(artifact_path, b"corrupt thumbnail")?;
    preview.request_thumbnail(source, Some(cache_root));
    let started = std::time::Instant::now();
    let corrupt_result = loop {
        if let Some(result) = preview.poll_decoded() {
            break result;
        }
        if started.elapsed() >= std::time::Duration::from_secs(1) {
            return Err("corrupt thumbnail repair timed out".into());
        }
        std::thread::yield_now();
    };
    assert!(corrupt_result.is_err());
    assert_eq!(
        layout.lookup(key, MediaArtifactKind::Thumbnail.extension())?,
        None
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}

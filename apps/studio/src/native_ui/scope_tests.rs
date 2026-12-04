//! Pure waveform and video scope tests; no UI or media needed.

#[test]
fn waveform_bars_preserve_bucket_peaks_and_bound_ui_nodes() {
    let points = (0..250)
        .map(|index| prism_audio::WaveformPoint {
            min: if index == 120 { -1.0 } else { -0.25 },
            max: 0.5,
            rms: 0.2,
        })
        .collect::<Vec<_>>();
    let bars = super::waveform_bars(&points, 96);
    assert!(bars.len() <= 96);
    assert!(bars.iter().any(|peak| (*peak - 1.0).abs() < f32::EPSILON));
    assert!(bars.iter().all(|peak| (0.0..=1.0).contains(peak)));
}

#[test]
fn waveform_range_projects_only_the_trimmed_source_interval() {
    let bars = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    assert_eq!(super::waveform_range(&bars, 0.25, 0.5), bars[2..6]);
    assert_eq!(super::waveform_range(&bars, 0.875, 0.5), bars[7..8]);
    assert!(super::waveform_range(&bars, 0.0, 0.0).is_empty());
}

#[test]
#[allow(clippy::float_cmp)]
fn luma_scope_is_bounded_normalized_and_tracks_brightness() {
    let mut rgba = Vec::new();
    for value in [0_u8, 0, 128, 255] {
        rgba.extend([value, value, value, 255]);
    }
    let scope = super::luma_scope(&rgba, 4, 4);
    assert_eq!(scope.len(), 4);
    assert_eq!(scope[0], 1.0);
    assert_eq!(scope[2], 0.5);
    assert_eq!(scope[3], 0.5);
    assert!(scope.iter().all(|value| (0.0..=1.0).contains(value)));
    assert!(super::luma_scope(&rgba, 0, 4).is_empty());
}

#[test]
fn luma_waveform_preserves_horizontal_brightness_ranges() {
    let rgba = [
        0, 0, 0, 255, 255, 255, 255, 255, 128, 128, 128, 255, 64, 64, 64, 255,
    ];
    let waveform = super::luma_waveform(&rgba, 2, 2, 2, 4);
    assert_eq!(waveform.len(), 2);
    assert!(waveform[0].low.abs() < f32::EPSILON);
    assert!((waveform[0].high - 128.0 / 255.0).abs() < 0.001);
    assert!((waveform[1].low - 64.0 / 255.0).abs() < 0.001);
    assert!((waveform[1].high - 1.0).abs() < f32::EPSILON);
    assert!(super::luma_waveform(&rgba, 0, 2, 2, 4).is_empty());
}

#[test]
fn vectorscope_places_neutral_and_saturated_samples_in_chroma_space() {
    let rgba = [128, 128, 128, 255, 255, 0, 0, 255];
    let scope = super::vectorscope(&rgba, 4, 8);
    assert_eq!(scope.len(), 16);
    assert!(
        (scope[10] - 1.0).abs() < f32::EPSILON,
        "neutral gray belongs at scope center"
    );
    assert!(
        (scope[1] - 1.0).abs() < f32::EPSILON,
        "red belongs above and left of center"
    );
    assert_eq!(scope.iter().filter(|density| **density > 0.0).count(), 2);
    assert!(super::vectorscope(&rgba, 0, 8).is_empty());
    assert!(super::vectorscope(&rgba, 4, 0).is_empty());
}

#[test]
fn the_rgb_parade_measures_each_channel_separately() {
    // One red pixel and one blue pixel, side by side.
    let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
    let parade = super::rgb_parade(&rgba, 2, 1, 2, 6);
    assert_eq!(parade.len(), 6, "two columns for each of red, green, blue");
    let (red, green, blue) = (&parade[0..2], &parade[2..4], &parade[4..6]);
    assert!((red[0].high - 1.0).abs() < f32::EPSILON && red[1].high.abs() < f32::EPSILON);
    assert!(green.iter().all(|column| column.high.abs() < f32::EPSILON));
    assert!(blue[0].high.abs() < f32::EPSILON && (blue[1].high - 1.0).abs() < f32::EPSILON);
    assert!(super::rgb_parade(&rgba, 0, 1, 2, 6).is_empty());
}

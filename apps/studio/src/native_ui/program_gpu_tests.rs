//! GPU playback (#509 part 2): which frames it draws, parity with export
//! and the CPU (opt-in, real media), and a 4K measurement.

use super::playback_resolution::PreviewScale;
use super::program_gpu::{GpuFrame, PlaybackLayer, PlaybackStack, ProgramGpu, playback_layers};
use crate::native_ui::PreviewWorker;
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    Clip, ClipBlendMode, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence,
    SequenceCanvas, Track, TrackKind, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::Arc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn clip(media_id: MediaAssetId, transform: ClipTransform) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
        speed: NORMAL_SPEED,
        transform,
    }
}

fn track(clips: Vec<Clip>) -> Track {
    Track {
        id: TrackId::new(),
        kind: TrackKind::Video,
        clips,
        locked: false,
        visible: true,
        muted: false,
    }
}

fn asset(id: MediaAssetId, path: String) -> MediaAsset {
    MediaAsset {
        id,
        source_path: path,
        proxy_path: None,
        proxy_source_fingerprint: None,
    }
}

/// `media` once per transform and mode, bottom first, on a canvas of
/// `width` × `height`.
fn stacked(
    media: &Path,
    layers: &[(ClipTransform, ClipBlendMode)],
    (width, height): (u32, u32),
) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("GPU playback");
    project.media.insert(
        media_id,
        asset(media_id, media.to_string_lossy().into_owned()),
    );
    let mut tracks = Vec::new();
    for (transform, mode) in layers {
        let clip = clip(media_id, *transform);
        project.set_clip_blend_mode(clip.id, *mode);
        tracks.push(track(vec![clip]));
    }
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks,
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(width, height)?)?;
    Ok((project, sequence_id))
}

fn half_size() -> ClipTransform {
    ClipTransform {
        scale_x: 0.5,
        scale_y: 0.5,
        position_x: 40.0,
        ..ClipTransform::default()
    }
}

/// Enlarged to fill a 4:3 canvas with a 16:9 picture.
fn filling() -> ClipTransform {
    ClipTransform {
        scale_x: 1.4,
        scale_y: 1.4,
        ..ClipTransform::default()
    }
}

fn found(
    project: &Project,
    sequence_id: SequenceId,
    time: RationalTime,
) -> Option<Vec<PlaybackLayer>> {
    found_stack(project, sequence_id, time).map(|stack| stack.layers)
}

fn found_stack(
    project: &Project,
    sequence_id: SequenceId,
    time: RationalTime,
) -> Option<PlaybackStack> {
    let rate = RationalTime::from_integer(30);
    playback_layers(
        project,
        &project.sequences[&sequence_id],
        time,
        |asset| PathBuf::from(&asset.source_path),
        |_| None,
        RationalTime::new(1, 30).unwrap_or(RationalTime::ZERO),
        rate,
        PreviewScale::FULL,
    )
}

#[test]
fn every_visible_track_plays_bottom_first() -> TestResult {
    let (mut project, sequence_id) = stacked(
        Path::new("/fixture.mp4"),
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Screen),
        ],
        (320, 180),
    )?;
    let time = RationalTime::new(1, 2)?;
    let layers = found(&project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    assert_eq!(layers.len(), 2);
    // A clip with no transform decodes fitted on black, as the CPU path
    // does; one with a transform decodes as a layer the GPU places.
    assert_eq!(layers[0].picture.look.motion, None);
    assert_eq!(layers[0].picture.transform, ClipTransform::default());
    assert_eq!(layers[1].picture.look.motion, Some(half_size()));
    assert_eq!(layers[1].picture.transform, half_size());
    assert_eq!(layers[1].mode, ClipBlendMode::Screen);
    assert_eq!(layers[0].picture.time, time);

    // Higher up too, a clip with no transform is fitted on black, as export
    // draws it.
    let (upper, upper_id) = stacked(
        Path::new("/fixture.mp4"),
        &[
            (half_size(), ClipBlendMode::Normal),
            (ClipTransform::default(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let upper_layers = found(&upper, upper_id, time).ok_or("the frame plays on the GPU")?;
    assert_eq!(upper_layers[1].picture.look.motion, None);

    if let Some(sequence) = project.sequences.get_mut(&sequence_id) {
        sequence.tracks[1].visible = false;
    }
    assert_eq!(
        found(&project, sequence_id, time).map(|layers| layers.len()),
        Some(1)
    );
    assert_eq!(
        found(&project, sequence_id, RationalTime::from_integer(3)).map(|layers| layers.len()),
        Some(0),
        "past every clip nothing plays"
    );
    Ok(())
}

/// Corner pins on the lower clip (no transform) and the upper (a layer),
/// the last effect on each.
fn pinned(project: &mut Project, sequence_id: SequenceId) {
    let pins = [
        [0.0, 0.1, 0.9, 0.0, 0.1, 1.0, 1.0, 0.85],
        [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
    ];
    let clips: Vec<ClipId> = project.sequences[&sequence_id]
        .tracks
        .iter()
        .map(|track| track.clips[0].id)
        .collect();
    for (clip, corners) in clips.into_iter().zip(pins) {
        project.set_clip_effects(
            clip,
            vec![
                VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.2 }),
                VideoEffect::new(VideoEffectKind::CornerPin { corners }),
            ],
        );
    }
}

#[test]
fn a_last_corner_pin_is_drawn_by_prism_during_gpu_playback() -> TestResult {
    let (mut project, sequence_id) = stacked(
        Path::new("/fixture.mp4"),
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Screen),
        ],
        (320, 180),
    )?;
    pinned(&mut project, sequence_id);
    let layers = found(&project, sequence_id, RationalTime::new(1, 2)?)
        .ok_or("the frame plays on the GPU")?;
    for layer in &layers {
        assert!(layer.picture.look.pin.is_some(), "Prism draws the pin");
        assert!(!layer.picture.look.effects.contains("geq"));
        assert!(
            layer.picture.look.effects.contains("lutyuv"),
            "the gamma stays"
        );
    }
    Ok(())
}

/// A vignette keyed from nothing at 0 s to full at 1 s on `clip_id`.
fn keyed_vignette(project: &mut Project, clip_id: ClipId) {
    project.set_clip_effects(
        clip_id,
        vec![VideoEffect::new(VideoEffectKind::Vignette { amount: 0.0 })],
    );
    let property = prism_project::AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    project.set_clip_keyframes(
        clip_id,
        [(0, 0.0), (1, 1.0)]
            .into_iter()
            .map(|(seconds, value)| prism_project::PropertyKeyframe {
                property,
                time: RationalTime::from_integer(seconds),
                value,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            })
            .collect(),
    );
}

#[test]
fn held_frames_and_keyed_effects_play_on_the_gpu_a_frame_at_a_time() -> TestResult {
    let time = RationalTime::new(1, 2)?;
    let (mut project, sequence_id) = stacked(
        Path::new("/fixture.mp4"),
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let tracks = &project.sequences[&sequence_id].tracks;
    let (keyed, held) = (tracks[0].clips[0].id, tracks[1].clips[0].id);
    keyed_vignette(&mut project, keyed);
    project.set_clip_hold(held, Some(RationalTime::new(1, 4)?));
    let layers = found(&project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    assert!(layers.iter().all(|layer| layer.picture.still));
    assert_eq!(
        layers[1].picture.time,
        RationalTime::new(1, 4)?,
        "the held frame"
    );
    assert!(layers[0].picture.look.effects.contains("vignette"));
    let ahead = super::program_gpu::made_ahead(
        &PlaybackStack {
            layers: layers.clone(),
            grades: Vec::new(),
        },
        |later| found_stack(&project, sequence_id, later),
        (time, RationalTime::new(1, 30)?),
    )
    .pictures;
    // Each coming frame of the keyed clip has its own look; the held frame
    // is the same picture throughout, and is listed once.
    let keyed_ahead = ahead
        .iter()
        .filter(|picture| picture.look.effects.contains("vignette"));
    assert_eq!(keyed_ahead.count(), ahead.len() - 1);
    assert!(ahead.len() >= 3, "{} pictures ahead", ahead.len());
    let quarter = RationalTime::new(1, 4)?;
    assert!(
        ahead.iter().all(
            |picture| picture.look.effects != layers[0].picture.look.effects
                || picture.time == quarter
        ),
        "the frames ahead are later frames"
    );
    Ok(())
}

#[test]
fn frames_the_gpu_cannot_draw_as_export_does_stay_on_the_cpu() -> TestResult {
    let time = RationalTime::new(1, 2)?;
    let layers = [
        (ClipTransform::default(), ClipBlendMode::Normal),
        (half_size(), ClipBlendMode::Normal),
    ];

    // An adjustment layer above with more than a colour grade.
    let (mut project, sequence_id) = stacked(Path::new("/fixture.mp4"), &layers, (320, 180))?;
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    project.set_clip_effects(
        adjustment,
        vec![
            warm(),
            VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 3.0 }),
        ],
    );
    assert!(found(&project, sequence_id, time).is_none());
    Ok(())
}

/// A white balance a colour table can carry.
fn warm() -> VideoEffect {
    VideoEffect::new(VideoEffectKind::BasicColor {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        temperature: 0.6,
        tint: -0.2,
    })
}

/// An adjustment layer with no effects on a new track inserted at
/// `track_index`, over the whole two seconds; its clip.
fn adjustment_above(
    project: &mut Project,
    sequence_id: SequenceId,
    track_index: usize,
) -> TestResult<ClipId> {
    let adjustment = MediaAssetId::new();
    project.media.insert(
        adjustment,
        asset(adjustment, prism_project::adjustment_layer_path(adjustment)),
    );
    let layer = clip(adjustment, ClipTransform::default());
    let id = layer.id;
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks
        .insert(track_index, track(vec![layer]));
    project.validate()?;
    Ok(id)
}

#[test]
fn colour_adjustment_layers_play_on_the_gpu_as_grades() -> TestResult {
    let time = RationalTime::new(1, 2)?;
    let (mut project, sequence_id) = stacked(
        Path::new("/fixture.mp4"),
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    // Between the two tracks: it grades V1 only.
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    // With no effects it changes nothing.
    let stack = found_stack(&project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    assert_eq!((stack.layers.len(), stack.grades.len()), (2, 0));
    project.set_clip_effects(adjustment, vec![warm()]);
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.6;
    let stack = found_stack(&project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    assert_eq!(stack.layers.len(), 2);
    let [grade] = stack.grades.as_slice() else {
        return Err(format!("{} grades", stack.grades.len()).into());
    };
    assert_eq!(grade.beneath, 1);
    assert!((grade.opacity - 0.6).abs() < f32::EPSILON);
    assert!(
        grade.filters.contains("colortemperature"),
        "{}",
        grade.filters
    );
    // A still grade is the same table for every coming frame.
    let frame = RationalTime::new(1, 30)?;
    let still = super::program_gpu::made_ahead(
        &stack,
        |later| found_stack(&project, sequence_id, later),
        (time, frame),
    );
    assert_eq!(still.grades, vec![grade.filters.clone()]);
    // Keyed, each coming frame has its own.
    project.set_clip_keyframes(
        adjustment,
        [(0, -0.8), (18, 0.8)]
            .into_iter()
            .map(|(tenths, value)| prism_project::PropertyKeyframe {
                property: prism_project::AnimatedProperty::Effect {
                    effect: 0,
                    setting: 3,
                },
                time: RationalTime::new(tenths, 10).unwrap_or(RationalTime::ZERO),
                value,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            })
            .collect(),
    );
    project.validate()?;
    let stack = found_stack(&project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    let keyed = super::program_gpu::made_ahead(
        &stack,
        |later| found_stack(&project, sequence_id, later),
        (time, frame),
    );
    assert!(
        keyed.grades.len() >= 2,
        "{} grades ahead",
        keyed.grades.len()
    );
    assert!(!keyed.grades.contains(&stack.grades[0].filters));
    Ok(())
}

#[test]
fn titles_on_their_own_layer_match_titles_drawn_on_the_frame() -> TestResult {
    use prism_project::{RgbaColor, TitleAlignment, TitleFontWeight, TitleStroke};
    let colour = |red, green, blue, alpha| RgbaColor {
        red,
        green,
        blue,
        alpha,
    };
    let title = prism_project::Title {
        id: prism_core::TitleId::new(),
        text: "Prism".to_owned(),
        font_family: "Unavailable Family".to_owned(),
        font_size: 40.0,
        font_weight: TitleFontWeight::Bold,
        alignment: TitleAlignment::Center,
        fill: colour(1.0, 0.9, 0.2, 0.8),
        stroke: Some(TitleStroke {
            color: colour(0.6, 0.0, 0.9, 1.0),
            width: 2.0,
        }),
        background: Some(colour(0.0, 0.0, 1.0, 0.5)),
        start: RationalTime::ZERO,
        duration: RationalTime::from_integer(3),
    };
    let style = prism_project::TitleStyle::default();
    let (width, height) = (320, 180);
    let frame: Vec<u8> = (0..width * height)
        .flat_map(|index| {
            #[allow(clippy::cast_possible_truncation)]
            let shade = (index % 251) as u8;
            [shade, 255 - shade, 90, 255]
        })
        .collect();
    let time = RationalTime::new(1, 2)?;

    let mut drawn_on = frame.clone();
    prism_render::render_styled_titles_rgba8(
        &mut drawn_on,
        width,
        height,
        &[(&title, style.clone())],
        time,
    )?;
    let mut plan = super::program_gpu::plan(
        &GpuFrame {
            layers: Vec::new(),
            grades: Vec::new(),
            titles: vec![(title, style)],
            timeline_time: time,
            canvas: SequenceCanvas::new(width, height)?,
            read_back: true,
            ahead: super::program_gpu::Ahead::default(),
        },
        Vec::new(),
        Vec::new(),
    )?;
    assert_eq!(plan.layers.len(), 1, "the titles are one layer");
    let below = prism_gpu::Picture::new(width, height, frame.clone()).ok_or("a picture")?;
    plan.layers.insert(
        0,
        prism_gpu::Layer::new(
            below,
            ClipTransform::default(),
            prism_gpu::BlendMode::Normal,
        ),
    );
    let laid_over = prism_gpu::render_cpu(&plan)?;
    let largest = drawn_on
        .iter()
        .zip(&laid_over)
        .map(|(left, right)| left.abs_diff(*right))
        .max()
        .unwrap_or(0);
    assert!(largest <= 2, "titles differ by {largest}");
    assert_ne!(drawn_on, frame, "the title is drawn");
    Ok(())
}

/// The GPU, on a device of its own as the window shares egui's.
fn program_gpu() -> TestResult<Arc<ProgramGpu>> {
    let renderer = prism_gpu::GpuRenderer::new()?;
    Ok(Arc::new(ProgramGpu::new(
        renderer.device().clone(),
        renderer.queue().clone(),
    )?))
}

/// The worker's next frame and whether it was drawn on the GPU.
fn next_frame(worker: &PreviewWorker) -> TestResult<(prism_media::DecodedVideoFrame, bool)> {
    let started = std::time::Instant::now();
    loop {
        if let Some(result) = worker.poll_decoded() {
            return Ok((result?.0, worker.last_frame_on_gpu()));
        }
        if started.elapsed() > std::time::Duration::from_secs(30) {
            return Err("the Program frame took over thirty seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn gpu_frame(
    project: &Project,
    sequence_id: SequenceId,
    time: RationalTime,
    read_back: bool,
) -> TestResult<GpuFrame> {
    let canvas = project
        .sequence_canvas(sequence_id)
        .ok_or("the sequence has a canvas")?;
    let stack = found_stack(project, sequence_id, time).ok_or("the frame plays on the GPU")?;
    // As the app asks for it: pictures decoded a frame at a time and
    // colour tables are started ahead.
    let ahead = super::program_gpu::made_ahead(
        &stack,
        |later| found_stack(project, sequence_id, later),
        (time, RationalTime::new(1, 30)?),
    );
    Ok(GpuFrame {
        layers: stack.layers,
        grades: stack.grades,
        titles: Vec::new(),
        timeline_time: time,
        canvas,
        read_back,
        ahead,
    })
}

fn mean_difference(left: &[u8], right: &[u8]) -> f64 {
    let error: u64 = left
        .iter()
        .zip(right)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = error as f64 / left.len().max(1) as f64;
    mean
}

fn tools() -> TestResult<(PathBuf, PathBuf)> {
    Ok((
        PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?),
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?),
    ))
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, a GPU and the generated media fixture"]
fn gpu_playback_matches_export_and_the_cpu() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!(
        "prism-gpu-playback-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let playhead = RationalTime::new(15, 30)?;
    let gpu = program_gpu()?;
    let turned = ClipTransform {
        scale_x: 0.6,
        scale_y: 0.6,
        rotation_degrees: 20.0,
        opacity: 0.7,
        ..ClipTransform::default()
    };
    let stacks = [
        (
            ClipTransform::default(),
            half_size(),
            ClipBlendMode::Normal,
            180,
        ),
        (
            ClipTransform::default(),
            half_size(),
            ClipBlendMode::Multiply,
            180,
        ),
        (
            ClipTransform::default(),
            half_size(),
            ClipBlendMode::Screen,
            180,
        ),
        // A 16:9 clip with no transform on a 4:3 canvas above one enlarged
        // to fill it: export draws its letterbox bars black over the track
        // beneath, and so does playback.
        (
            filling(),
            ClipTransform::default(),
            ClipBlendMode::Normal,
            240,
        ),
    ];
    for (index, (lower, upper, mode, height)) in stacks.into_iter().enumerate() {
        let (project, sequence_id) = stacked(
            &fixture,
            &[
                (lower, ClipBlendMode::Normal),
                (upper, mode),
                (turned, ClipBlendMode::Normal),
            ],
            (320, height),
        )?;
        let output = directory.join(format!("{index}-{}.mp4", mode.name()));
        prism_export::BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
            &project,
            sequence_id,
            &prism_export::SequenceMp4ExportRequest {
                width: 320,
                height,
                frame_rate: RationalTime::from_integer(30),
                video_bitrate_kbps: 4_000,
                audio_bitrate_kbps: 192,
                output: output.clone(),
            },
        )?;
        let exported = prism_media::FfmpegReferenceDecoder::new(&ffmpeg)
            .decode_video_frame_rgba(&output, 0, playhead, 320, height)?;

        let worker = PreviewWorker::new();
        worker.set_gpu(Some(Arc::clone(&gpu)));
        worker.request_playback_layers(gpu_frame(&project, sequence_id, playhead, true)?);
        let (with_gpu, drawn_on_gpu) = next_frame(&worker)?;
        assert!(drawn_on_gpu, "{mode:?}: the frame is drawn on the GPU");
        let from_export = mean_difference(&exported.rgba, &with_gpu.rgba);
        assert!(
            from_export <= 7.0,
            "{mode:?}: GPU playback differs from export by {from_export:.2}"
        );

        // The same frame without a GPU, as after a failure.
        let cpu_worker = PreviewWorker::new();
        cpu_worker.request_playback_layers(gpu_frame(&project, sequence_id, playhead, true)?);
        let (fallback, drawn_on_gpu) = next_frame(&cpu_worker)?;
        assert!(!drawn_on_gpu);
        let largest = with_gpu
            .rgba
            .iter()
            .zip(&fallback.rgba)
            .map(|(left, right)| left.abs_diff(*right))
            .max()
            .unwrap_or(0);
        assert!(largest <= 2, "{mode:?}: GPU and CPU differ by {largest}");

        // Without readback the frame stays in the texture.
        worker.request_playback_layers(gpu_frame(&project, sequence_id, playhead, false)?);
        let (shown, drawn_on_gpu) = next_frame(&worker)?;
        assert!(drawn_on_gpu && shown.rgba.is_empty());
        assert_eq!((shown.width, shown.height), (320, height));
        let (texture, _) = gpu.texture().ok_or("the texture holds the frame")?;
        assert_eq!((texture.width(), texture.height()), (320, height));
        std::fs::remove_file(&output)?;
    }
    std::fs::remove_dir(&directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, a GPU and the generated media fixture"]
fn corner_pinned_gpu_playback_matches_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let (mut project, sequence_id) = stacked(
        &fixture,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Screen),
        ],
        (320, 180),
    )?;
    pinned(&mut project, sequence_id);
    let output =
        std::env::temp_dir().join(format!("prism-gpu-pin-{}.mp4", SequenceId::new().as_uuid()));
    let playhead = RationalTime::new(15, 30)?;
    prism_export::BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &prism_export::SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let exported = prism_media::FfmpegReferenceDecoder::new(&ffmpeg)
        .decode_video_frame_rgba(&output, 0, playhead, 320, 180)?;
    std::fs::remove_file(&output)?;
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    worker.request_playback_layers(gpu_frame(&project, sequence_id, playhead, true)?);
    let (with_gpu, drawn_on_gpu) = next_frame(&worker)?;
    assert!(drawn_on_gpu, "the frame is drawn on the GPU");
    let from_export = mean_difference(&exported.rgba, &with_gpu.rgba);
    eprintln!("corner-pinned GPU playback differs from export by {from_export:.2}");
    assert!(
        from_export <= 7.0,
        "differs from export by {from_export:.2}"
    );
    Ok(())
}

/// A testsrc2 source of `seconds` at `size`, at 30 fps.
fn test_source(ffmpeg: &Path, size: &str, seconds: u32) -> TestResult<PathBuf> {
    let source = std::env::temp_dir().join(format!(
        "prism-gpu-still-{}.mp4",
        SequenceId::new().as_uuid()
    ));
    let status = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate=30"))
        .arg("-t")
        .arg(seconds.to_string())
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()?;
    if !status.success() {
        return Err("the source was not made".into());
    }
    Ok(source)
}

/// V1: a clip with a vignette keyed across its first second, then a
/// half-second dissolve centred at 1.5 s (it starts between two frames)
/// into a second clip. V2: a half-size clip holding the frame at 0.25 s.
fn held_and_keyed(source: &Path) -> TestResult<(Project, SequenceId)> {
    let (mut project, sequence_id) = stacked(
        source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    let outgoing = &mut sequence.tracks[0].clips[0];
    outgoing.source_duration = RationalTime::new(3, 2)?;
    let (outgoing_id, media_id) = (outgoing.id, outgoing.media_id);
    let incoming = Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::new(3, 2)?,
        source_start: RationalTime::from_integer(2),
        source_duration: RationalTime::new(3, 2)?,
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    };
    sequence.transitions.push(prism_project::Transition {
        id: prism_core::TransitionId::new(),
        outgoing_clip: outgoing_id,
        incoming_clip: incoming.id,
        duration: RationalTime::new(1, 2)?,
        alignment: prism_project::TransitionAlignment::Centered,
        kind: prism_project::TransitionKind::Dissolve,
    });
    sequence.tracks[0].clips.push(incoming);
    let held = &mut sequence.tracks[1].clips[0];
    held.source_duration = RationalTime::from_integer(3);
    let held = held.id;
    keyed_vignette(&mut project, outgoing_id);
    project.set_clip_hold(held, Some(RationalTime::new(1, 4)?));
    project.validate()?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn held_and_keyed_gpu_playback_matches_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 4)?;
    let (project, sequence_id) = held_and_keyed(&source)?;
    let output = std::env::temp_dir().join(format!(
        "prism-gpu-held-{}.mp4",
        SequenceId::new().as_uuid()
    ));
    prism_export::BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &prism_export::SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let mut worst = 0.0_f64;
    // Keyed, then inside the dissolve (keyed outgoing side), then after.
    for frame in [10, 20, 40, 45, 50, 70] {
        let playhead = RationalTime::new(frame, 30)?;
        let exported = prism_media::FfmpegReferenceDecoder::new(&ffmpeg)
            .decode_video_frame_rgba(&output, 0, playhead, 320, 180)?;
        worker.request_playback_layers(gpu_frame(&project, sequence_id, playhead, true)?);
        let (with_gpu, drawn_on_gpu) = next_frame(&worker)?;
        assert!(drawn_on_gpu, "frame {frame} is drawn on the GPU");
        let from_export = mean_difference(&exported.rgba, &with_gpu.rgba);
        eprintln!("frame {frame}: {from_export:.2}");
        worst = worst.max(from_export);
    }
    std::fs::remove_file(&output)?;
    std::fs::remove_file(&source)?;
    eprintln!("held and keyed GPU playback differs from export by up to {worst:.2}");
    assert!(worst <= 7.0, "differs from export by {worst:.2}");
    Ok(())
}

/// The worst mean difference between the export of `project` and GPU
/// playback of it from 0 s, frame after frame as playback asks for them, at
/// the frames `compared` (30 fps, 320 × 180).
fn played_in_order(
    (ffmpeg, ffprobe): (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    compared: &[i64],
) -> TestResult<f64> {
    let output = std::env::temp_dir().join(format!(
        "prism-gpu-in-order-{}.mp4",
        SequenceId::new().as_uuid()
    ));
    prism_export::BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence(
        project,
        sequence_id,
        &prism_export::SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let mut worst = 0.0_f64;
    for frame in 0..=compared.iter().copied().max().unwrap_or(0) {
        let playhead = RationalTime::new(frame, 30)?;
        worker.request_playback_layers(gpu_frame(project, sequence_id, playhead, true)?);
        let (with_gpu, drawn_on_gpu) = next_frame(&worker)?;
        assert!(drawn_on_gpu, "frame {frame} is drawn on the GPU");
        if !compared.contains(&frame) {
            continue;
        }
        let exported = prism_media::FfmpegReferenceDecoder::new(ffmpeg)
            .decode_video_frame_rgba(&output, 0, playhead, 320, 180)?;
        let from_export = mean_difference(&exported.rgba, &with_gpu.rgba);
        eprintln!("frame {frame}: {from_export:.2}");
        worst = worst.max(from_export);
    }
    std::fs::remove_file(&output)?;
    Ok(worst)
}

/// Two tracks, each streamed from its own decoder, played in order: every
/// track keeps moving (#558; the second decoder used to end the first).
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn streamed_tracks_all_move_during_gpu_playback() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 3)?;
    let (project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let worst = played_in_order(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &[0, 10, 25, 40, 55],
    )?;
    std::fs::remove_file(&source)?;
    eprintln!("streamed GPU playback differs from export by up to {worst:.2}");
    assert!(worst <= 7.0, "differs from export by {worst:.2}");
    Ok(())
}

/// Two streamed tracks slowed to half speed (#565): V1 blends its frames,
/// V2 (at half size) draws them along the motion. Playback makes the same
/// new frames as export, between source frames too.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn smooth_slow_motion_gpu_playback_matches_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 3)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let half = RationalTime::new(1, 2)?;
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    let clips: Vec<ClipId> = sequence
        .tracks
        .iter_mut()
        .map(|track| {
            track.clips[0].speed = half;
            track.clips[0].id
        })
        .collect();
    project.set_clip_frame_sampling(clips[0], prism_project::FrameSampling::Blend);
    project.set_clip_frame_sampling(clips[1], prism_project::FrameSampling::OpticalFlow);
    project.validate()?;
    let stack = found_stack(&project, sequence_id, RationalTime::new(5, 30)?)
        .ok_or("the frame plays on the GPU")?;
    let sampled: Vec<_> = stack
        .layers
        .iter()
        .map(|layer| layer.picture.look.sampling)
        .collect();
    assert_eq!(
        sampled,
        [
            prism_export::frame_sampling_mode(prism_project::FrameSampling::Blend),
            prism_export::frame_sampling_mode(prism_project::FrameSampling::OpticalFlow),
        ]
    );
    // Odd frames fall between source frames.
    let worst = played_in_order(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &[0, 5, 31, 47, 63],
    )?;
    std::fs::remove_file(&source)?;
    eprintln!("smooth slow motion GPU playback differs from export by up to {worst:.2}");
    // With the nearest frame in playback, frames between source frames
    // differ by up to 4.1; with the clips' sampling, by 2.8.
    assert!(worst <= 3.3, "differs from export by {worst:.2}");
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn colour_adjustment_gpu_playback_matches_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 3)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    // Between the tracks, at 60%, its temperature keyed from cool to warm.
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    project.set_clip_effects(adjustment, vec![warm()]);
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.6;
    project.set_clip_keyframes(
        adjustment,
        [(0, -0.8), (18, 0.8)]
            .into_iter()
            .map(|(tenths, value)| prism_project::PropertyKeyframe {
                property: prism_project::AnimatedProperty::Effect {
                    effect: 0,
                    setting: 3,
                },
                time: RationalTime::new(tenths, 10).unwrap_or(RationalTime::ZERO),
                value,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            })
            .collect(),
    );
    project.validate()?;
    let worst = played_in_order(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &[0, 10, 25, 40, 55],
    )?;
    std::fs::remove_file(&source)?;
    eprintln!("graded GPU playback differs from export by up to {worst:.2}");
    assert!(worst <= 7.0, "differs from export by {worst:.2}");
    Ok(())
}

/// Two streamed tracks with an adjustment layer between them whose effects
/// map colours on the RGBA stack (#560): a LUT at 70%, exposure with
/// contrast and saturation, and a gamma, at 75% opacity.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn wider_grade_gpu_playback_matches_export() -> TestResult {
    use std::fmt::Write as _;
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 3)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let cube = source.with_extension("cube");
    let mut text = String::from("LUT_3D_SIZE 3\n");
    for blue in 0..3_u8 {
        for green in 0..3_u8 {
            for red in 0..3_u8 {
                let [r, g, b] = [red, green, blue].map(|value| f64::from(value) / 2.0);
                let _ = writeln!(text, "{:.4} {:.4} {:.4}", r.sqrt(), g * 0.8 + 0.1, b * b);
            }
        }
    }
    std::fs::write(&cube, text)?;
    let lut = prism_core::LutId::new();
    project.set_lut_path(lut, cube.to_string_lossy().into_owned());
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    project.set_clip_effects(
        adjustment,
        vec![
            VideoEffect::new(VideoEffectKind::Lut {
                lut,
                intensity: 0.7,
            }),
            VideoEffect::new(VideoEffectKind::BasicColor {
                exposure: 0.3,
                contrast: 0.2,
                saturation: -0.3,
                temperature: 0.0,
                tint: 0.0,
            }),
            VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.2 }),
        ],
    );
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.75;
    project.validate()?;
    let grades = found_stack(&project, sequence_id, RationalTime::ZERO)
        .ok_or("the frame plays on the GPU")?
        .grades;
    assert!(grades.len() == 1 && grades[0].filters.contains("lut3d"));
    let worst = played_in_order(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &[0, 10, 25, 40, 55],
    )?;
    std::fs::remove_file(&cube)?;
    std::fs::remove_file(&source)?;
    eprintln!("wider-graded GPU playback differs from export by up to {worst:.2}");
    assert!(worst <= 7.0, "differs from export by {worst:.2}");
    Ok(())
}

/// Two streamed tracks with a masked colour adjustment layer between them
/// (#562): an ellipse moving by keyframes, exposure with contrast and
/// saturation, a path mask and a gamma, at 80% opacity.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn masked_grade_gpu_playback_matches_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let source = test_source(&ffmpeg, "320x180", 3)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Normal),
        ],
        (320, 180),
    )?;
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    project.set_clip_effects(
        adjustment,
        vec![
            VideoEffect::new(VideoEffectKind::Mask {
                center_x: 0.4,
                center_y: 0.5,
                width: 0.6,
                height: 0.8,
                roundness: 0.8,
                feather: 0.3,
                invert: 0.0,
            }),
            VideoEffect::new(VideoEffectKind::BasicColor {
                exposure: 0.4,
                contrast: 0.2,
                saturation: -0.3,
                temperature: 0.0,
                tint: 0.0,
            }),
            VideoEffect::new(VideoEffectKind::PathMask {
                points: prism_project::DEFAULT_MASK_POINTS,
                count: 4,
                feather: 0.05,
                expansion: 0.1,
                invert: 0.0,
                shapes: prism_project::MaskShapes::one(4),
            }),
            VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.3 }),
        ],
    );
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.8;
    project.set_clip_keyframes(
        adjustment,
        [(0, 0.25), (18, 0.75)]
            .into_iter()
            .map(|(tenths, value)| prism_project::PropertyKeyframe {
                property: prism_project::AnimatedProperty::Effect {
                    effect: 0,
                    setting: 0,
                },
                time: RationalTime::new(tenths, 10).unwrap_or(RationalTime::ZERO),
                value,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            })
            .collect(),
    );
    project.validate()?;
    let stack = found_stack(&project, sequence_id, RationalTime::ZERO)
        .ok_or("the frame plays on the GPU")?;
    assert!(stack.grades.len() == 1 && stack.grades[0].mask.is_some());
    let worst = played_in_order(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &[0, 10, 25, 40, 55],
    )?;
    std::fs::remove_file(&source)?;
    eprintln!("masked-grade GPU playback differs from export by up to {worst:.2}");
    assert!(worst <= 7.0, "differs from export by {worst:.2}");
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU; measures keyed 1080p playback"]
fn keyed_1080p_playback() -> TestResult {
    let (ffmpeg, _) = tools()?;
    let source = test_source(&ffmpeg, "1920x1080", 2)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[(ClipTransform::default(), ClipBlendMode::Normal)],
        (1920, 1080),
    )?;
    let clip = project.sequences[&sequence_id].tracks[0].clips[0].id;
    keyed_vignette(&mut project, clip);
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let each = play(&worker, &project, sequence_id, 30)?;
    std::fs::remove_file(&source)?;
    eprintln!(
        "keyed-effect 1080p playback: {:.1} ms per frame",
        each.as_secs_f64() * 1000.0
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU; measures graded 1080p playback"]
fn graded_1080p_playback() -> TestResult {
    let (ffmpeg, _) = tools()?;
    let source = test_source(&ffmpeg, "1920x1080", 2)?;
    let (mut project, sequence_id) = stacked(
        &source,
        &[(ClipTransform::default(), ClipBlendMode::Normal)],
        (1920, 1080),
    )?;
    let adjustment = adjustment_above(&mut project, sequence_id, 1)?;
    project.set_clip_effects(adjustment, vec![warm()]);
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let still = play(&worker, &project, sequence_id, 30)?;
    project.set_clip_keyframes(
        adjustment,
        [(0, -0.8), (18, 0.8)]
            .into_iter()
            .map(|(tenths, value)| prism_project::PropertyKeyframe {
                property: prism_project::AnimatedProperty::Effect {
                    effect: 0,
                    setting: 3,
                },
                time: RationalTime::new(tenths, 10).unwrap_or(RationalTime::ZERO),
                value,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            })
            .collect(),
    );
    project.validate()?;
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let keyed = play(&worker, &project, sequence_id, 30)?;
    std::fs::remove_file(&source)?;
    eprintln!(
        "graded 1080p playback: {:.1} ms per frame still, {:.1} ms keyed",
        still.as_secs_f64() * 1000.0,
        keyed.as_secs_f64() * 1000.0
    );
    Ok(())
}

/// Plays `frames` frames of `project` through `worker`, returning the
/// mean time per frame after the first.
fn play(
    worker: &PreviewWorker,
    project: &Project,
    sequence_id: SequenceId,
    frames: i64,
) -> TestResult<std::time::Duration> {
    let mut started = None;
    for frame in 0..frames {
        worker.request_playback_layers(gpu_frame(
            project,
            sequence_id,
            RationalTime::new(frame, 30)?,
            false,
        )?);
        next_frame(worker)?;
        started.get_or_insert_with(std::time::Instant::now);
    }
    let elapsed = started.map_or_else(std::time::Duration::default, |started| started.elapsed());
    Ok(elapsed / u32::try_from(frames - 1)?)
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU; measures 4K playback"]
fn four_k_four_track_playback() -> TestResult {
    let (ffmpeg, _) = tools()?;
    let directory = std::env::temp_dir().join(format!(
        "prism-gpu-playback-4k-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let source = directory.join("uhd.mp4");
    let status = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=3840x2160:rate=30",
            "-t",
            "3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()?;
    assert!(status.success(), "the 4K source was made");
    let (project, sequence_id) = stacked(
        &source,
        &[
            (ClipTransform::default(), ClipBlendMode::Normal),
            (half_size(), ClipBlendMode::Screen),
            (
                ClipTransform {
                    scale_x: 0.4,
                    scale_y: 0.4,
                    rotation_degrees: 15.0,
                    opacity: 0.8,
                    ..ClipTransform::default()
                },
                ClipBlendMode::Normal,
            ),
            (
                ClipTransform {
                    scale_x: 0.3,
                    scale_y: 0.3,
                    position_x: -900.0,
                    ..ClipTransform::default()
                },
                ClipBlendMode::Multiply,
            ),
        ],
        (3840, 2160),
    )?;
    let gpu_worker = PreviewWorker::new();
    gpu_worker.set_gpu(Some(program_gpu()?));
    let with_gpu = play(&gpu_worker, &project, sequence_id, 60)?;
    let cpu_worker = PreviewWorker::new();
    let without = play(&cpu_worker, &project, sequence_id, 60)?;
    eprintln!(
        "4K, four tracks: GPU {:.1} ms a frame ({:.1} fps), CPU {:.1} ms ({:.1} fps)",
        with_gpu.as_secs_f64() * 1_000.0,
        1.0 / with_gpu.as_secs_f64(),
        without.as_secs_f64() * 1_000.0,
        1.0 / without.as_secs_f64(),
    );
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU; measures corner-pinned playback"]
fn corner_pinned_1080p_playback() -> TestResult {
    let (ffmpeg, _) = tools()?;
    let source = std::env::temp_dir().join(format!(
        "prism-pin-1080p-{}.mp4",
        SequenceId::new().as_uuid()
    ));
    let status = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=30",
        ])
        .args([
            "-t",
            "2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()?;
    assert!(status.success(), "the 1080p source was made");
    let (mut project, sequence_id) = stacked(
        &source,
        &[(ClipTransform::default(), ClipBlendMode::Normal)],
        (1920, 1080),
    )?;
    let clip = project.sequences[&sequence_id].tracks[0].clips[0].id;
    project.set_clip_effects(
        clip,
        vec![VideoEffect::new(VideoEffectKind::CornerPin {
            corners: [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
        })],
    );
    let worker = PreviewWorker::new();
    worker.set_gpu(Some(program_gpu()?));
    let each = play(&worker, &project, sequence_id, 30)?;
    std::fs::remove_file(&source)?;
    eprintln!(
        "corner-pinned 1080p playback: {:.1} ms per frame",
        each.as_secs_f64() * 1000.0
    );
    Ok(())
}

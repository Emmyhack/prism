//! Opt-in GPU export (#509 part 3): the same sequence exported with the
//! `FFmpeg` graph and on the GPU, compared frame by frame; sequences the
//! GPU path does not draw use the graph and say why; and (ignored) a 4K
//! timing. Opt-in: needs `PRISM_FFMPEG`, `PRISM_FFPROBE` and a GPU.

use prism_core::{ClipId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId};
use prism_export::{
    BasicMp4Exporter, ExportFormat, PictureRenderer, ProResFlavour, SequenceExport,
    SequenceExportOptions, SequenceMp4ExportRequest,
};
use prism_project::{
    AnimatedProperty, Clip, ClipBlendMode, ClipTransform, ColorWheel, KeyframeInterpolation,
    MediaAsset, NORMAL_SPEED, Project, PropertyKeyframe, RgbaColor, Sequence, SequenceCanvas,
    Title, TitleAlignment, TitleFontWeight, Track, TrackKind, Transition, TransitionAlignment,
    TransitionDirection, TransitionKind, TransitionSettings, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn folder(name: &str) -> TestResult<PathBuf> {
    let folder = std::env::temp_dir().join(format!(
        "prism-gpu-export-{name}-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&folder)?;
    Ok(folder)
}

/// A `seconds`-long H.264 picture of `size` with a tone.
fn source(ffmpeg: &Path, path: &Path, size: &str, seconds: u32) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate=30"))
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args([
            "-t",
            &seconds.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
        ])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(path)
        .status()?;
    if !status.success() {
        return Err("the source was not made".into());
    }
    Ok(())
}

fn clip(
    media_id: MediaAssetId,
    start: i64,
    source_start: i64,
    seconds: i64,
    transform: ClipTransform,
) -> TestResult<Clip> {
    Ok(Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::new(start, 10)?,
        source_start: RationalTime::new(source_start, 10)?,
        source_duration: RationalTime::new(seconds, 10)?,
        speed: NORMAL_SPEED,
        transform,
    })
}

fn track(kind: TrackKind, clips: Vec<Clip>) -> Track {
    Track {
        id: TrackId::new(),
        kind,
        clips,
        locked: false,
        visible: true,
        muted: false,
    }
}

/// Three seconds on `canvas`. V1 is two clips with a half-second push
/// between them, which starts between two frames (1.25 s at 30 fps).
/// V2 is the picture at half size in Screen. V3 moves and turns by
/// keyframes at 70% opacity. A title shows from 1 s to 2 s, and A1 is the
/// tone.
#[allow(clippy::too_many_lines)]
fn sequence(media: &Path, (width, height): (u32, u32)) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("GPU export");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let first = clip(media_id, 0, 0, 15, ClipTransform::default())?;
    let second = clip(media_id, 15, 20, 15, ClipTransform::default())?;
    let half = clip(
        media_id,
        0,
        5,
        30,
        ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            position_x: 0.15 * f32::from(u16::try_from(width)?),
            ..ClipTransform::default()
        },
    )?;
    let moving = clip(
        media_id,
        0,
        0,
        30,
        ClipTransform {
            scale_x: 0.4,
            scale_y: 0.4,
            opacity: 0.7,
            ..ClipTransform::default()
        },
    )?;
    project.set_clip_blend_mode(half.id, ClipBlendMode::Screen);
    // Corner pins Prism draws itself (#546): after another effect on a
    // transformed layer, and alone on a clip with no transform that a push
    // brings in.
    project.set_clip_effects(
        half.id,
        vec![
            VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.3 }),
            VideoEffect::new(VideoEffectKind::CornerPin {
                corners: [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
            }),
        ],
    );
    project.set_clip_effects(
        second.id,
        vec![VideoEffect::new(VideoEffectKind::CornerPin {
            corners: [0.0, 0.1, 0.9, 0.0, 0.1, 1.0, 1.0, 0.85],
        })],
    );
    let key = |property, seconds: i64, value| -> TestResult<PropertyKeyframe> {
        Ok(PropertyKeyframe {
            property,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation: KeyframeInterpolation::Linear,
        })
    };
    let wide = f32::from(u16::try_from(width)?);
    project.set_clip_keyframes(
        moving.id,
        vec![
            key(AnimatedProperty::PositionX, 0, -0.3 * wide)?,
            key(AnimatedProperty::PositionX, 2, 0.3 * wide)?,
            key(AnimatedProperty::Rotation, 0, 0.0)?,
            key(AnimatedProperty::Rotation, 2, 40.0)?,
        ],
    );
    let transition = Transition {
        id: TransitionId::new(),
        outgoing_clip: first.id,
        incoming_clip: second.id,
        duration: RationalTime::new(1, 2)?,
        alignment: TransitionAlignment::Centered,
        kind: TransitionKind::Push,
    };
    project.set_transition_settings(
        transition.id,
        TransitionSettings {
            direction: TransitionDirection::Left,
            ..TransitionSettings::default()
        },
    );
    let tone = clip(media_id, 0, 0, 30, ClipTransform::default())?;
    let white = RgbaColor {
        red: 1.0,
        green: 1.0,
        blue: 1.0,
        alpha: 1.0,
    };
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: vec![transition],
            titles: vec![Title {
                id: TitleId::new(),
                text: "Prism".to_owned(),
                font_family: "Inter".to_owned(),
                font_size: f32::from(u16::try_from(height)?) / 6.0,
                font_weight: TitleFontWeight::Bold,
                alignment: TitleAlignment::Center,
                fill: white,
                stroke: None,
                background: Some(RgbaColor {
                    alpha: 0.5,
                    ..white
                }),
                start: RationalTime::from_integer(1),
                duration: RationalTime::from_integer(1),
            }],
            tracks: vec![
                track(TrackKind::Video, vec![first, second]),
                track(TrackKind::Video, vec![half]),
                track(TrackKind::Video, vec![moving]),
                track(TrackKind::Audio, vec![tone]),
            ],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(width, height)?)?;
    Ok((project, sequence_id))
}

fn export(
    (ffmpeg, ffprobe): (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    (width, height): (u32, u32),
    output: &Path,
    (render_on_gpu, format): (bool, ExportFormat),
) -> TestResult<(SequenceExport, std::time::Duration)> {
    let request = SequenceMp4ExportRequest {
        width,
        height,
        frame_rate: RationalTime::from_integer(30),
        video_bitrate_kbps: 20_000,
        audio_bitrate_kbps: 192,
        output: output.to_path_buf(),
    };
    let options = SequenceExportOptions {
        render_on_gpu,
        format,
        ..SequenceExportOptions::default()
    };
    let started = std::time::Instant::now();
    let done = BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_options(
        project,
        sequence_id,
        &request,
        &options,
        None,
        |_| {},
    )?;
    Ok((done, started.elapsed()))
}

/// Every frame of `file`, decoded to 8-bit RGB.
fn frames(ffmpeg: &Path, file: &Path) -> TestResult<Vec<Vec<u8>>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output
        .stdout
        .chunks_exact(320 * 180 * 3)
        .map(<[u8]>::to_vec)
        .collect())
}

/// The largest mean difference between frames of `left` and `right`,
/// which have the same 90 frames.
fn worst_difference(ffmpeg: &Path, left: &Path, right: &Path) -> TestResult<f64> {
    let expected = frames(ffmpeg, left)?;
    let actual = frames(ffmpeg, right)?;
    assert_eq!(expected.len(), actual.len(), "the same number of frames");
    assert_eq!(expected.len(), 90);
    Ok(expected
        .iter()
        .zip(&actual)
        .map(|(expected, actual)| mean_difference(expected, actual))
        .fold(0.0, f64::max))
}

fn mean_difference(left: &[u8], right: &[u8]) -> f64 {
    let total: u64 = left
        .iter()
        .zip(right)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = total as f64 / left.len().max(1) as f64;
    mean
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn gpu_export_matches_the_ffmpeg_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("parity")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let size = (320, 180);
    let (project, sequence_id) = sequence(&media, size)?;
    let graph = folder.join("graph.mp4");
    let gpu = folder.join("gpu.mp4");
    let (by_graph, _) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &graph,
        (false, ExportFormat::H264Mp4),
    )?;
    let (on_gpu, _) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &gpu,
        (true, ExportFormat::H264Mp4),
    )?;
    assert_eq!(by_graph.picture, PictureRenderer::Ffmpeg);
    assert_eq!(on_gpu.picture, PictureRenderer::Gpu);
    assert_eq!(on_gpu.report.has_audio, by_graph.report.has_audio);
    assert!(on_gpu.report.has_audio, "the tone is kept");
    assert_eq!(on_gpu.report.duration, by_graph.report.duration);

    // In H.264 the encoder adds its own noise to any difference; ProRes HQ
    // shows the pictures almost as composited.
    let h264 = worst_difference(&ffmpeg, &graph, &gpu)?;
    let hq = ExportFormat::ProRes(ProResFlavour::Hq);
    let (graph_hq, gpu_hq) = (folder.join("graph.mov"), folder.join("gpu.mov"));
    export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &graph_hq,
        (false, hq),
    )?;
    let (done, _) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &gpu_hq,
        (true, hq),
    )?;
    assert_eq!(done.picture, PictureRenderer::Gpu);
    let prores = worst_difference(&ffmpeg, &graph_hq, &gpu_hq)?;
    eprintln!("worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(
        h264 <= 1.0,
        "the GPU export differs by up to {h264:.2} in H.264"
    );
    assert!(
        prores <= 1.0,
        "the GPU export differs by up to {prores:.2} in ProRes HQ"
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn sequences_the_gpu_path_does_not_draw_use_the_graph_and_say_why() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("declined")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let (mut project, sequence_id) = sequence(&media, (320, 180))?;
    let adjustment = adjustment_layer(&mut project, sequence_id)?;
    project.set_clip_effects(
        adjustment,
        vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
            radius: 3.0,
        })],
    );
    project.validate()?;
    let output = folder.join("adjusted.mp4");
    let (done, _) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        (320, 180),
        &output,
        (true, ExportFormat::H264Mp4),
    )?;
    assert_eq!(
        done.picture,
        PictureRenderer::FfmpegInstead("adjustment layers beyond colour grades".to_owned())
    );
    assert!(output.is_file());
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// Turns V2's clip into an adjustment layer over V1, with no effects yet;
/// its id.
fn adjustment_layer(project: &mut Project, sequence_id: SequenceId) -> TestResult<ClipId> {
    let layer = MediaAssetId::new();
    project.media.insert(
        layer,
        MediaAsset {
            id: layer,
            source_path: prism_project::adjustment_layer_path(layer),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    let adjustment = &mut sequence.tracks[1].clips[0];
    adjustment.media_id = layer;
    adjustment.transform = ClipTransform::default();
    let adjustment = adjustment.id;
    project.set_clip_blend_mode(adjustment, ClipBlendMode::Normal);
    project.set_clip_effects(adjustment, Vec::new());
    Ok(adjustment)
}

/// The worst frame between the graph's export and the GPU's, in H.264 and
/// in `ProRes` HQ; the GPU must draw the sequence.
fn parity(
    (ffmpeg, ffprobe): (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    size: (u32, u32),
    folder: &Path,
) -> TestResult<(f64, f64)> {
    let mut worst = Vec::new();
    for (format, extension) in [
        (ExportFormat::H264Mp4, "mp4"),
        (ExportFormat::ProRes(ProResFlavour::Hq), "mov"),
    ] {
        let graph = folder.join(format!("graph.{extension}"));
        let gpu = folder.join(format!("gpu.{extension}"));
        export(
            (ffmpeg, ffprobe),
            (project, sequence_id),
            size,
            &graph,
            (false, format),
        )?;
        let (done, _) = export(
            (ffmpeg, ffprobe),
            (project, sequence_id),
            size,
            &gpu,
            (true, format),
        )?;
        assert_eq!(done.picture, PictureRenderer::Gpu);
        worst.push(worst_difference(ffmpeg, &graph, &gpu)?);
    }
    Ok((worst[0], worst[1]))
}

/// The parity sequence with what the GPU path drew through the graph
/// before #549: V2's clip holds a frame; V3's clip, which moves by
/// keyframes, is remapped with a freeze in the middle; V1's outgoing
/// clip has a vignette keyed across it and into its push; and the title
/// fades in and scales out.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn held_frames_keyed_effects_and_animated_titles_match_the_ffmpeg_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("wider")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let size = (320, 180);
    let (mut project, sequence_id) = sequence(&media, size)?;
    let tracks = &project.sequences[&sequence_id].tracks;
    let (first, half, moving) = (
        tracks[0].clips[0].id,
        tracks[1].clips[0].id,
        tracks[2].clips[0].id,
    );
    let title = project.sequences[&sequence_id].titles[0].id;
    project.set_clip_hold(half, Some(RationalTime::new(1, 2)?));
    let point = |timeline: i64, source: RationalTime| prism_timeline::RetimePoint {
        timeline_time: RationalTime::from_integer(timeline),
        source_time: source,
    };
    project.set_clip_time_remap(
        moving,
        Some(vec![
            point(0, RationalTime::ZERO),
            point(1, RationalTime::new(1, 2)?),
            point(2, RationalTime::new(1, 2)?),
            point(3, RationalTime::from_integer(3)),
        ]),
    );
    project.set_clip_effects(
        first,
        vec![VideoEffect::new(VideoEffectKind::Vignette { amount: 0.0 })],
    );
    let vignette = AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    project.set_clip_keyframes(
        first,
        [(0, 0.0), (14, 1.0)]
            .into_iter()
            .map(|(tenths, value)| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: vignette,
                    time: RationalTime::new(tenths, 10)?,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    let moves = |kind| -> TestResult<prism_project::TitleMove> {
        Ok(prism_project::TitleMove {
            kind,
            duration: RationalTime::new(3, 10)?,
            ease: prism_project::TitleEase::EaseOut,
        })
    };
    project.set_title_style(
        title,
        prism_project::TitleStyle {
            animation: prism_project::TitleAnimation {
                entrance: Some(moves(prism_project::TitleMoveKind::Fade)?),
                exit: Some(moves(prism_project::TitleMoveKind::Scale)?),
                motion: prism_project::TitleMotion::Still,
            },
            ..prism_project::TitleStyle::default()
        },
    );
    project.validate()?;
    let (h264, prores) = parity((&ffmpeg, &ffprobe), (&project, sequence_id), size, &folder)?;
    eprintln!("worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(h264 <= 1.0, "differs by up to {h264:.2} in H.264");
    assert!(prores <= 1.0, "differs by up to {prores:.2} in ProRes HQ");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// V2's clip as a colour adjustment layer: it grades V1 (a push between
/// corner-pinned clips) and not V3's clip or the title above it. Once
/// opaque and still, once faded with its temperature keyed from cool to
/// warm, a table a frame.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn colour_adjustment_layers_match_the_ffmpeg_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("graded")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let size = (320, 180);
    let (mut project, sequence_id) = sequence(&media, size)?;
    let adjustment = adjustment_layer(&mut project, sequence_id)?;
    project.set_clip_effects(
        adjustment,
        vec![
            VideoEffect::new(VideoEffectKind::ColorWheels {
                wheels: [
                    ColorWheel {
                        hue: 200.0,
                        amount: 0.4,
                        lightness: -0.1,
                    },
                    ColorWheel::NEUTRAL,
                    ColorWheel {
                        hue: 40.0,
                        amount: 0.3,
                        lightness: 0.05,
                    },
                ],
            }),
            VideoEffect::new(VideoEffectKind::BasicColor {
                exposure: 0.0,
                contrast: 0.0,
                saturation: 0.0,
                temperature: 0.6,
                tint: -0.2,
            }),
        ],
    );
    project.validate()?;
    let (h264, prores) = parity((&ffmpeg, &ffprobe), (&project, sequence_id), size, &folder)?;
    eprintln!("still grade, worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(h264 <= 1.0, "still: differs by up to {h264:.2} in H.264");
    assert!(
        prores <= 1.0,
        "still: differs by up to {prores:.2} in ProRes HQ"
    );
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.6;
    let temperature = AnimatedProperty::Effect {
        effect: 1,
        setting: 3,
    };
    project.set_clip_keyframes(
        adjustment,
        [(0, -0.8), (20, 0.8)]
            .into_iter()
            .map(|(tenths, value)| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: temperature,
                    time: RationalTime::new(tenths, 10)?,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.validate()?;
    let keyed = folder.join("keyed");
    std::fs::create_dir(&keyed)?;
    let (h264, prores) = parity((&ffmpeg, &ffprobe), (&project, sequence_id), size, &keyed)?;
    eprintln!("keyed grade, worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(h264 <= 1.0, "keyed: differs by up to {h264:.2} in H.264");
    assert!(
        prores <= 1.0,
        "keyed: differs by up to {prores:.2} in ProRes HQ"
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// V2's clip as an adjustment layer with effects that map colours on the
/// RGBA stack (#560): a LUT at 70%, exposure with contrast and saturation,
/// a hue and saturation change and a gamma, at 75% opacity.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn wider_colour_grades_match_the_ffmpeg_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("wider-grades")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let size = (320, 180);
    let (mut project, sequence_id) = sequence(&media, size)?;
    let cube = folder.join("look.cube");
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
    let adjustment = adjustment_layer(&mut project, sequence_id)?;
    let mut ranges = [prism_project::HueRange::NEUTRAL; 6];
    ranges[2] = prism_project::HueRange {
        hue: 25.0,
        saturation: -0.4,
        luminance: 0.1,
    };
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
            VideoEffect::new(VideoEffectKind::HueSaturation { ranges }),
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
    let (h264, prores) = parity((&ffmpeg, &ffprobe), (&project, sequence_id), size, &folder)?;
    eprintln!("wider grade, worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(h264 <= 1.0, "differs by up to {h264:.2} in H.264");
    assert!(prores <= 1.0, "differs by up to {prores:.2} in ProRes HQ");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// V2's clip as a masked colour adjustment layer (#562): an ellipse moving
/// by keyframes, exposure with contrast and saturation, a path mask between
/// the colour effects, and a gamma, at 80% opacity.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn masked_colour_grades_match_the_ffmpeg_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("masked-grades")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "320x180", 4)?;
    let size = (320, 180);
    let (mut project, sequence_id) = sequence(&media, size)?;
    let adjustment = adjustment_layer(&mut project, sequence_id)?;
    project.set_clip_effects(adjustment, masked_grade());
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks[1]
        .clips[0]
        .transform
        .opacity = 0.8;
    // The ellipse's centre moves from left to right.
    let centre = AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    project.set_clip_keyframes(
        adjustment,
        [(0, 0.25), (20, 0.75)]
            .into_iter()
            .map(|(tenths, value)| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: centre,
                    time: RationalTime::new(tenths, 10)?,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.validate()?;
    let (h264, prores) = parity((&ffmpeg, &ffprobe), (&project, sequence_id), size, &folder)?;
    eprintln!("masked grade, worst frame: H.264 {h264:.2}, ProRes HQ {prores:.2}");
    assert!(h264 <= 1.0, "differs by up to {h264:.2} in H.264");
    assert!(prores <= 1.0, "differs by up to {prores:.2} in ProRes HQ");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// An ellipse mask, exposure with contrast and saturation, a path mask and
/// a gamma.
fn masked_grade() -> Vec<VideoEffect> {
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
    ]
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU; measures a 4K export"]
fn four_k_export_on_the_gpu_and_with_the_graph() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = folder("4k")?;
    let media = folder.join("source.mp4");
    source(&ffmpeg, &media, "3840x2160", 4)?;
    let size = (3840, 2160);
    let (project, sequence_id) = sequence(&media, size)?;
    let (_, by_graph) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &folder.join("graph.mp4"),
        (false, ExportFormat::H264Mp4),
    )?;
    let (done, on_gpu) = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        size,
        &folder.join("gpu.mp4"),
        (true, ExportFormat::H264Mp4),
    )?;
    assert_eq!(done.picture, PictureRenderer::Gpu);
    eprintln!(
        "4K, three seconds, three tracks and a title: FFmpeg graph {:.1} s, GPU {:.1} s",
        by_graph.as_secs_f64(),
        on_gpu.as_secs_f64()
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

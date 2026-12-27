//! Stacked Program frames: the compositor step, the layers found at the
//! playhead, and (opt-in, real media) parity with export.

use super::{PreviewLayer, layers_at, needs_stacking, stack_rgba};
use crate::native_ui::PreviewWorker;
use crate::native_ui::playback_resolution::PreviewScale;
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    Clip, ClipBlendMode, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence,
    SequenceCanvas, Track, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::PathBuf;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn stacking_uses_the_compositor_equation() -> TestResult {
    let below = [200, 100, 50, 255, 200, 100, 50, 255, 200, 100, 50, 255];
    // Opaque, half transparent and fully transparent pixels of one colour.
    let layer = [100, 150, 200, 255, 100, 150, 200, 128, 100, 150, 200, 0];

    let mut multiplied = below;
    stack_rgba(&mut multiplied, &layer, ClipBlendMode::Multiply)?;
    // 200*100/255, 100*150/255, 50*200/255.
    assert_eq!(&multiplied[0..4], &[78, 59, 39, 255]);
    // Half alpha lands halfway between the picture beneath and the multiply.
    assert_eq!(&multiplied[4..8], &[139, 79, 45, 255]);
    assert_eq!(
        &multiplied[8..12],
        &below[8..12],
        "transparent changes nothing"
    );

    let mut normal = below;
    stack_rgba(&mut normal, &layer, ClipBlendMode::Normal)?;
    assert_eq!(&normal[0..4], &[100, 150, 200, 255]);
    Ok(())
}

fn clip(media_id: MediaAssetId, transform: ClipTransform) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(1),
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

/// The fixture on V1, and on V2 at half size with `mode`.
fn two_layers(media: &std::path::Path, mode: ClipBlendMode) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Layers");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let lower = clip(media_id, ClipTransform::default());
    let upper = clip(
        media_id,
        ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            position_x: 40.0,
            ..ClipTransform::default()
        },
    );
    project.set_clip_blend_mode(upper.id, mode);
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![track(vec![lower]), track(vec![upper])],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

fn layers(project: &Project, sequence_id: SequenceId, time: RationalTime) -> Vec<PreviewLayer> {
    layers_at(
        project,
        &project.sequences[&sequence_id],
        time,
        |asset| PathBuf::from(&asset.source_path),
        |_| None,
        RationalTime::new(1, 30).unwrap_or(RationalTime::ZERO),
        PreviewScale::FULL,
    )
}

#[test]
fn layers_are_found_bottom_first_with_their_modes() -> TestResult {
    let (mut project, sequence_id) =
        two_layers(std::path::Path::new("/fixture.mp4"), ClipBlendMode::Screen)?;
    let found = layers(&project, sequence_id, RationalTime::new(1, 2)?);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].mode, ClipBlendMode::Normal);
    assert_eq!(found[0].transform, ClipTransform::default());
    assert_eq!(found[1].mode, ClipBlendMode::Screen);
    assert!((found[1].transform.scale_x - 0.5).abs() < f32::EPSILON);
    assert!(needs_stacking(&found));

    // A hidden upper track leaves the single clip, which needs no stacking.
    if let Some(sequence) = project.sequences.get_mut(&sequence_id) {
        sequence.tracks[1].visible = false;
    }
    let found = layers(&project, sequence_id, RationalTime::new(1, 2)?);
    assert_eq!(found.len(), 1);
    assert!(!needs_stacking(&found));
    // Past every clip there is nothing.
    assert!(layers(&project, sequence_id, RationalTime::from_integer(2)).is_empty());
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn stacked_program_frames_match_export_for_each_mode() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!(
        "prism-layers-preview-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let playhead = RationalTime::new(15, 30)?;
    for mode in [
        ClipBlendMode::Normal,
        ClipBlendMode::Multiply,
        ClipBlendMode::Screen,
    ] {
        let (project, sequence_id) = two_layers(&fixture, mode)?;
        let output = directory.join(format!("{}.mp4", mode.name()));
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
        let found = layers(&project, sequence_id, playhead);
        let worker = PreviewWorker::new();
        worker.request_program_layers(found, playhead, Vec::new(), SequenceCanvas::new(320, 180)?);
        let started = std::time::Instant::now();
        let preview = loop {
            if let Some(result) = worker.poll_decoded() {
                break result?.0;
            }
            if started.elapsed() > std::time::Duration::from_secs(10) {
                return Err("stacked preview exceeded ten seconds".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let error: u64 = exported
            .rgba
            .iter()
            .zip(&preview.rgba)
            .map(|(left, right)| u64::from(left.abs_diff(*right)))
            .sum();
        #[allow(clippy::cast_precision_loss)]
        let mean = error as f64 / exported.rgba.len() as f64;
        assert!(
            mean <= 7.0,
            "{mode:?}: preview differs from export by {mean:.2}"
        );
        // The upper layer is seen: the right half differs from V1 alone.
        let alone = prism_media::FfmpegReferenceDecoder::new(&ffmpeg)
            .decode_video_frame_rgba(&fixture, 0, playhead, 320, 180)?;
        let changed: u64 = alone
            .rgba
            .iter()
            .zip(&preview.rgba)
            .map(|(left, right)| u64::from(left.abs_diff(*right)))
            .sum();
        assert!(changed > 0, "{mode:?}: the upper layer is not shown");
        std::fs::remove_file(&output)?;
    }
    std::fs::remove_dir(&directory)?;
    Ok(())
}

/// Two parts of the fixture cut together at 0.5 s with a centred 10-frame
/// `kind` transition with `settings` (frames 10 to 19).
fn styled_cut(
    media: &std::path::Path,
    (kind, settings): (
        prism_project::TransitionKind,
        prism_project::TransitionSettings,
    ),
) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Styled cut");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let half = RationalTime::new(1, 2)?;
    let first = Clip {
        source_duration: half,
        ..clip(media_id, ClipTransform::default())
    };
    let second = Clip {
        timeline_start: half,
        source_start: RationalTime::new(3, 5)?,
        source_duration: RationalTime::new(2, 5)?,
        ..clip(media_id, ClipTransform::default())
    };
    let transition = prism_project::Transition {
        id: prism_core::TransitionId::new(),
        outgoing_clip: first.id,
        incoming_clip: second.id,
        duration: RationalTime::new(1, 3)?,
        alignment: prism_project::TransitionAlignment::Centered,
        kind,
    };
    project.set_transition_settings(transition.id, settings);
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: vec![transition],
            titles: Vec::new(),
            tracks: vec![track(vec![first, second])],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn moving_transitions_show_in_the_program_monitor_as_in_export() -> TestResult {
    use prism_project::{TransitionDirection, TransitionKind, TransitionSettings};
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!(
        "prism-styled-preview-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    // The window's fourth frame: 30% through.
    let playhead = RationalTime::new(13, 30)?;
    let towards = |direction, softness| TransitionSettings {
        direction,
        softness,
        ..TransitionSettings::default()
    };
    let soft = |softness| TransitionSettings {
        softness,
        ..TransitionSettings::default()
    };
    for (index, style) in [
        (TransitionKind::Wipe, towards(TransitionDirection::Down, 20)),
        (TransitionKind::Push, towards(TransitionDirection::Left, 0)),
        (TransitionKind::Slide, towards(TransitionDirection::Up, 0)),
        (TransitionKind::IrisRound, soft(20)),
        (TransitionKind::IrisBox, soft(0)),
        (TransitionKind::ClockWipe, soft(10)),
        (
            TransitionKind::DipToColour,
            TransitionSettings {
                colour: [20, 140, 200],
                ..TransitionSettings::default()
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (project, sequence_id) = styled_cut(&fixture, style)?;
        let output = directory.join(format!("styled-{index}.mp4"));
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
        let found = layers(&project, sequence_id, playhead);
        assert_eq!(
            found
                .first()
                .and_then(|layer| layer.dissolve.as_ref())
                .map(|blend| (blend.kind, blend.settings)),
            Some(style)
        );
        let worker = PreviewWorker::new();
        worker.request_program_layers(found, playhead, Vec::new(), SequenceCanvas::new(320, 180)?);
        let started = std::time::Instant::now();
        let preview = loop {
            if let Some(result) = worker.poll_decoded() {
                break result?.0;
            }
            if started.elapsed() > std::time::Duration::from_secs(10) {
                return Err("styled preview exceeded ten seconds".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let error: u64 = exported
            .rgba
            .iter()
            .zip(&preview.rgba)
            .map(|(left, right)| u64::from(left.abs_diff(*right)))
            .sum();
        #[allow(clippy::cast_precision_loss)]
        let mean = error as f64 / exported.rgba.len() as f64;
        assert!(
            mean <= 7.0,
            "{style:?}: preview differs from export by {mean:.2}"
        );
        std::fs::remove_file(&output)?;
    }
    std::fs::remove_dir(&directory)?;
    Ok(())
}

/// Waits for the worker's next decoded frame.
fn next_frame(worker: &PreviewWorker) -> TestResult<prism_media::DecodedVideoFrame> {
    let started = std::time::Instant::now();
    loop {
        if let Some(result) = worker.poll_decoded() {
            return Ok(result?.0);
        }
        if started.elapsed() > std::time::Duration::from_secs(10) {
            return Err("the Program frame took over ten seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A red V1 clip from `red` under an adjustment layer with Black & White on
/// V2, both from zero, and the layer's clip.
fn adjusted_red(red: &std::path::Path) -> TestResult<(Project, SequenceId, prism_core::ClipId)> {
    let (red_id, layer, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Adjust");
    project.media.insert(
        red_id,
        MediaAsset {
            id: red_id,
            source_path: red.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    project.media.insert(
        layer,
        MediaAsset {
            id: layer,
            source_path: prism_project::adjustment_layer_path(layer),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let adjustment = clip(layer, ClipTransform::default());
    project.set_clip_effects(
        adjustment.id,
        vec![prism_project::VideoEffect::new(
            prism_project::VideoEffectKind::BlackAndWhite,
        )],
    );
    let adjustment_id = adjustment.id;
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(vec![clip(red_id, ClipTransform::default())]),
                track(vec![adjustment]),
            ],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id, adjustment_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn an_adjustment_layer_changes_the_layers_beneath_in_paused_frames() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let directory =
        std::env::temp_dir().join(format!("prism-adjust-{}", SequenceId::new().as_uuid()));
    std::fs::create_dir(&directory)?;
    let red = directory.join("red.mp4");
    let status = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x180:r=30",
            "-t",
            "1",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(&red)
        .status()?;
    if !status.success() {
        return Err("could not generate a source".into());
    }
    let (mut project, sequence_id, adjustment_id) = adjusted_red(&red)?;
    let canvas = SequenceCanvas::new(320, 180)?;
    let playhead = RationalTime::new(15, 30)?;
    let centre = |frame: &prism_media::DecodedVideoFrame| {
        let index = (90 * 320 + 160) * 4;
        [
            frame.rgba[index],
            frame.rgba[index + 1],
            frame.rgba[index + 2],
        ]
    };
    let worker = PreviewWorker::new();
    let found = layers(&project, sequence_id, playhead);
    assert!(found[1].adjustment && needs_stacking(&found));
    worker.request_program_layers(found, playhead, Vec::new(), canvas);
    let [r, g, b] = centre(&next_frame(&worker)?);
    assert!(
        r.abs_diff(g) < 12 && g.abs_diff(b) < 12 && r > 30,
        "V1 turns grey under the layer: {:?}",
        [r, g, b]
    );
    // At half opacity the red comes half back.
    let half = ClipTransform {
        opacity: 0.5,
        ..ClipTransform::default()
    };
    if let Some(clip) = project
        .sequences
        .get_mut(&sequence_id)
        .and_then(|sequence| sequence.tracks[1].clips.first_mut())
        .filter(|clip| clip.id == adjustment_id)
    {
        clip.transform = half;
    }
    worker.request_program_layers(
        layers(&project, sequence_id, playhead),
        playhead,
        Vec::new(),
        canvas,
    );
    let [half_r, half_g, _] = centre(&next_frame(&worker)?);
    assert!(
        half_r > r + 40 && half_g < g,
        "half way back to red: {:?}",
        [half_r, half_g]
    );
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}

#[test]
fn a_matte_is_the_transparency_in_grey() {
    let mut rgba = [10, 200, 30, 255, 10, 200, 30, 128, 10, 200, 30, 0];
    super::matte_rgba(&mut rgba);
    assert_eq!(rgba, [255, 255, 255, 255, 128, 128, 128, 255, 0, 0, 0, 255]);
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn a_keyed_clip_shows_the_track_beneath_and_its_matte() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let directory =
        std::env::temp_dir().join(format!("prism-matte-{}", SequenceId::new().as_uuid()));
    std::fs::create_dir(&directory)?;
    let (red, screen) = (directory.join("red.mp4"), directory.join("screen.mp4"));
    for (path, picture) in [
        (&red, "color=c=red:s=320x180:r=30"),
        (
            &screen,
            "color=c=0x2EB82E:s=320x180:r=30,drawbox=x=120:y=50:w=80:h=80:color=0x96AA96:t=fill",
        ),
    ] {
        let status = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", picture, "-t", "1"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
            .arg(path)
            .status()?;
        if !status.success() {
            return Err("could not generate a source".into());
        }
    }
    let (red_id, screen_id, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Matte");
    for (id, path) in [(red_id, &red), (screen_id, &screen)] {
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: path.to_string_lossy().into_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    let keyed = clip(screen_id, ClipTransform::default());
    project.set_clip_effects(
        keyed.id,
        vec![prism_project::VideoEffect::new(
            prism_project::VideoEffectKind::ChromaKey {
                key: prism_project::GREEN_SCREEN,
                spill: 1.0,
            },
        )],
    );
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(vec![clip(red_id, ClipTransform::default())]),
                track(vec![keyed]),
            ],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    let playhead = RationalTime::new(15, 30)?;
    let found = layers(&project, sequence_id, playhead);
    let canvas = SequenceCanvas::new(320, 180)?;
    let at = |frame: &prism_media::DecodedVideoFrame, x: usize, y: usize| {
        let index = (y * 320 + x) * 4;
        [
            frame.rgba[index],
            frame.rgba[index + 1],
            frame.rgba[index + 2],
        ]
    };
    let worker = PreviewWorker::new();
    worker.request_program_layers(found.clone(), playhead, Vec::new(), canvas);
    let program = next_frame(&worker)?;
    let [red_level, green_level, blue_level] = at(&program, 250, 20);
    assert!(
        red_level > 200 && green_level < 50 && blue_level < 50,
        "the screen shows the red track: {:?}",
        at(&program, 250, 20)
    );
    let [red_level, green_level, _] = at(&program, 160, 90);
    assert!(
        red_level > 120 && green_level.abs_diff(red_level) < 15,
        "the subject stays, despilled: {:?}",
        at(&program, 160, 90)
    );
    let top = found.last().ok_or("no layers")?.clone();
    worker.request_program_matte(top, playhead, canvas);
    let matte = next_frame(&worker)?;
    assert!(
        at(&matte, 250, 20).iter().all(|&level| level < 20),
        "keyed out is black"
    );
    assert!(
        at(&matte, 160, 90).iter().all(|&level| level > 235),
        "kept is white"
    );
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}

//! Video effects reach exported pixels, in both the plain and the transformed
//! clip paths, and a bypassed effect changes nothing. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas, Track,
    TrackKind, VideoEffect, VideoEffectKind,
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

/// Mean colourfulness (|R-G| + |G-B|) and mean horizontal edge energy
/// ((pixel - right neighbour)^2, green) of the frame centre at `seconds`.
fn measure(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<(f64, f64)> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=160:90:80:45,format=rgb24"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    let pixels = output.stdout;
    if pixels.len() != 160 * 90 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    let mut colour = 0.0;
    let mut detail = 0.0;
    for row in pixels.chunks_exact(160 * 3) {
        for (index, pixel) in row.chunks_exact(3).enumerate() {
            let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f64::from);
            colour += (red - green).abs() + (green - blue).abs();
            if let Some(next) = row.get((index + 1) * 3..(index + 2) * 3) {
                detail += (f64::from(next[1]) - green).powi(2);
            }
        }
    }
    let count = 160.0 * 90.0;
    Ok((colour / count, detail / count))
}

fn clip(media_id: MediaAssetId, start: i64, transform: ClipTransform) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(1),
        speed: NORMAL_SPEED,
        transform,
    }
}

/// Four 1 s clips of the same colourful source: none, Black & White,
/// a bypassed Black & White, and a blur on a transformed clip.
fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Effects");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let moved = ClipTransform {
        position_x: 1.0,
        ..ClipTransform::default()
    };
    let clips = vec![
        clip(media_id, 0, ClipTransform::default()),
        clip(media_id, 1, ClipTransform::default()),
        clip(media_id, 2, ClipTransform::default()),
        clip(media_id, 3, moved),
    ];
    let ids: Vec<ClipId> = clips.iter().map(|clip| clip.id).collect();
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips,
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_clip_effects(
        ids[1],
        vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
    );
    project.set_clip_effects(
        ids[2],
        vec![VideoEffect {
            enabled: false,
            kind: VideoEffectKind::BlackAndWhite,
            limits_next: false,
        }],
    );
    project.set_clip_effects(
        ids[3],
        vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
            radius: 20.0,
        })],
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

/// A stack holding LUT `lut` at full intensity.
fn whole_lut(lut: prism_core::LutId) -> Vec<VideoEffect> {
    vec![VideoEffect::new(VideoEffectKind::Lut {
        lut,
        intensity: 1.0,
    })]
}

/// Writes a 2-point 3D `.cube` LUT that inverts every channel.
fn write_inverting_cube(path: &Path) -> TestResult {
    use std::fmt::Write as _;
    let mut text = String::from("LUT_3D_SIZE 2\n");
    for blue in 0..2 {
        for green in 0..2 {
            for red in 0..2 {
                writeln!(text, "{} {} {}", 1 - red, 1 - green, 1 - blue)?;
            }
        }
    }
    std::fs::write(path, text)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn effects_change_exported_pixels_and_bypassed_ones_do_not() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-effects-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("bars.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("effects.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;

    let plain = measure(&ffmpeg, &output, 0.5)?;
    let grey = measure(&ffmpeg, &output, 1.5)?;
    let bypassed = measure(&ffmpeg, &output, 2.5)?;
    let blurred = measure(&ffmpeg, &output, 3.5)?;
    assert!(plain.0 > 40.0, "the source is colourful: {plain:?}");
    assert!(grey.0 < 6.0, "Black & White removes colour: {grey:?}");
    assert!(
        (bypassed.0 - plain.0).abs() < plain.0 * 0.1,
        "a bypassed effect changes nothing: {bypassed:?} vs {plain:?}"
    );
    assert!(
        blurred.1 < plain.1 * 0.3,
        "the blur softens detail on a transformed clip: {blurred:?} vs {plain:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// The average red, green and blue (0 to 255) of the frame at `seconds`.
fn mean_rgb(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<[f64; 3]> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    let pixels = output.stdout;
    if pixels.len() != 320 * 180 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    let mut sums = [0.0; 3];
    for pixel in pixels.chunks_exact(3) {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += f64::from(*value);
        }
    }
    Ok(sums.map(|sum| sum / (320.0 * 180.0)))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn colour_wheels_and_curves_change_exported_colour_and_tone() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-grade-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("bars.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let blue = prism_project::ColorWheel {
        hue: 240.0,
        amount: 0.6,
        lightness: 0.0,
    };
    project.set_clip_effects(
        ids[1],
        vec![VideoEffect::new(VideoEffectKind::ColorWheels {
            wheels: [blue; 3],
        })],
    );
    project.set_clip_effects(
        ids[2],
        vec![VideoEffect::new(VideoEffectKind::Curves {
            curves: [
                [0.0, 0.1, 0.25, 0.45, 1.0],
                prism_project::IDENTITY_CURVE,
                prism_project::IDENTITY_CURVE,
                prism_project::IDENTITY_CURVE,
            ],
        })],
    );
    project.set_clip_effects(ids[3], Vec::new());
    project.validate()?;
    let output = folder.join("grade.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let plain = mean_rgb(&ffmpeg, &output, 0.5)?;
    let wheels = mean_rgb(&ffmpeg, &output, 1.5)?;
    let curves = mean_rgb(&ffmpeg, &output, 2.5)?;
    assert!(
        wheels[2] - wheels[0] > plain[2] - plain[0] + 20.0,
        "the wheels push toward blue: {wheels:?} vs {plain:?}"
    );
    // The test pattern is mostly pure colours at 0 or 255, which a curve
    // pinned at both ends keeps, so the mean moves less than the midtones
    // do (mid grey goes from 128 to 64 with this curve).
    assert!(
        curves
            .iter()
            .zip(plain)
            .all(|(curved, plain)| *curved < plain - 4.0),
        "the lowered master curve darkens every channel: {curves:?} vs {plain:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_lut_at_an_awkward_path_changes_export_and_a_missing_one_is_refused() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-lut-{}", std::process::id()));
    // Quotes, brackets, commas, semicolons and colons all need escaping.
    let name = if cfg!(windows) {
        "it's [odd], a;b"
    } else {
        "it's [odd], a;b:c"
    };
    let looks = folder.join(name);
    std::fs::create_dir_all(&looks)?;
    let media = folder.join("bars.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (cube, mesh) = write_inverting_luts(&looks)?;
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let lut = prism_core::LutId::new();
    project.set_lut_path(lut, cube.to_string_lossy().into_owned());
    project.set_clip_effects(ids[1], whole_lut(lut));
    let mesh_id = prism_core::LutId::new();
    project.set_lut_path(mesh_id, mesh.to_string_lossy().into_owned());
    project.set_clip_effects(ids[2], whole_lut(mesh_id));
    let one_d = looks.join("invert-1d.cube");
    std::fs::write(&one_d, "LUT_1D_SIZE 2\n1 1 1\n0 0 0\n")?;
    let one_d_id = prism_core::LutId::new();
    project.set_lut_path(one_d_id, one_d.to_string_lossy().into_owned());
    project.set_clip_effects(ids[3], whole_lut(one_d_id));
    project.validate()?;
    let output = folder.join("lut.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    exporter.export_sequence_with_control(&project, sequence_id, &request, None, |_| {})?;
    let plain = mean_rgb(&ffmpeg, &output, 0.5)?;
    for time in [1.5, 2.5, 3.5] {
        let inverted = mean_rgb(&ffmpeg, &output, time)?;
        for (plain, inverted) in plain.iter().zip(inverted) {
            assert!(
                (plain + inverted - 255.0).abs() < 12.0,
                "the LUT at {time}s inverts: {inverted:?} vs {plain:?}"
            );
        }
    }
    // Moved away, the export is refused before FFmpeg runs, naming the file.
    std::fs::remove_file(&cube)?;
    let second = SequenceMp4ExportRequest {
        output: folder.join("missing.mp4"),
        ..request
    };
    let refused =
        exporter.export_sequence_with_control(&project, sequence_id, &second, None, |_| {});
    assert!(
        matches!(&refused, Err(prism_export::ExportError::InvalidSource(path)) if *path == cube),
        "{refused:?}"
    );
    project.set_clip_effects(
        ids[1],
        vec![VideoEffect {
            enabled: false,
            kind: VideoEffectKind::Lut {
                lut,
                intensity: 1.0,
            },
            limits_next: false,
        }],
    );
    exporter.export_sequence_with_control(&project, sequence_id, &second, None, |_| {})?;
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

fn write_inverting_luts(looks: &Path) -> TestResult<(PathBuf, PathBuf)> {
    // A 2-point cube that inverts every channel.
    let cube = looks.join("invert.cube");
    let mut text = String::from("LUT_3D_SIZE 2\n");
    for blue in 0..2 {
        for green in 0..2 {
            for red in 0..2 {
                writeln!(text, "{} {} {}", 1 - red, 1 - green, 1 - blue)?;
            }
        }
    }
    std::fs::write(&cube, text)?;
    // A 17-point 3DL mesh stores the blue axis fastest and uses 12-bit values.
    let mesh = looks.join("invert.3dl");
    let steps = (0..=16)
        .map(|step| (step * 4095 + 8) / 16)
        .collect::<Vec<_>>();
    let mut text = steps
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    text.push('\n');
    for red in &steps {
        for green in &steps {
            for blue in &steps {
                writeln!(text, "{} {} {}", 4095 - red, 4095 - green, 4095 - blue)?;
            }
        }
    }
    std::fs::write(&mesh, text)?;
    Ok((cube, mesh))
}

/// The average brightness (0 to 255) of a 40×24 corner of the frame at
/// `seconds`.
fn corner(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<f64> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=40:24:0:0,format=gray"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.len() != 40 * 24 {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output
        .stdout
        .iter()
        .map(|value| f64::from(*value))
        .sum::<f64>()
        / (40.0 * 24.0))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_keyframed_effect_setting_changes_over_the_exported_clip() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-keyed-fx-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("grey.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0xb0b0b0:s=320x180:r=30:d=2")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let clip_id = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips[0]
        .id;
    project.set_clip_effects(
        clip_id,
        vec![VideoEffect::new(VideoEffectKind::Vignette { amount: 0.0 })],
    );
    let vignette = prism_project::AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    project.set_clip_keyframes(
        clip_id,
        [(0, 0.0), (29, 1.0)]
            .into_iter()
            .map(
                |(frame, value)| -> TestResult<prism_project::PropertyKeyframe> {
                    Ok(prism_project::PropertyKeyframe {
                        property: vignette,
                        time: RationalTime::new(frame, 30)?,
                        value,
                        interpolation: prism_project::KeyframeInterpolation::Linear,
                    })
                },
            )
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.validate()?;
    let output = folder.join("keyed.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let (start, middle, end) = (
        corner(&ffmpeg, &output, 0.0)?,
        corner(&ffmpeg, &output, 0.5)?,
        corner(&ffmpeg, &output, 0.95)?,
    );
    assert!(
        start > middle + 10.0 && middle > end + 10.0,
        "the corner darkens as the vignette grows: {start} {middle} {end}"
    );
    check_animated_dissolve(&mut project, sequence_id, &request, &ffmpeg, &ffprobe)?;
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

fn check_animated_dissolve(
    project: &mut Project,
    sequence_id: SequenceId,
    request: &SequenceMp4ExportRequest,
    ffmpeg: &Path,
    ffprobe: &Path,
) -> TestResult {
    use prism_project::{
        AnimatedProperty, KeyframeInterpolation, PropertyKeyframe, Transition, TransitionAlignment,
        TransitionKind,
    };
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    let (outgoing_clip, incoming_clip) = (
        sequence.tracks[0].clips[0].id,
        sequence.tracks[0].clips[1].id,
    );
    sequence.tracks[0].clips[1].source_start = RationalTime::new(2, 5)?;
    sequence.transitions.push(Transition {
        id: prism_core::TransitionId::new(),
        outgoing_clip,
        incoming_clip,
        duration: RationalTime::new(4, 5)?,
        alignment: TransitionAlignment::Centered,
        kind: TransitionKind::Dissolve,
    });
    project.set_clip_effects(
        incoming_clip,
        vec![VideoEffect::new(VideoEffectKind::Vignette { amount: 0.0 })],
    );
    project.set_clip_keyframes(
        incoming_clip,
        vec![PropertyKeyframe {
            property: AnimatedProperty::Effect {
                effect: 0,
                setting: 0,
            },
            time: RationalTime::ZERO,
            value: 1.0,
            interpolation: KeyframeInterpolation::Hold,
        }],
    );
    project.validate()?;
    let output = request.output.with_file_name("dissolve.mp4");
    let request = SequenceMp4ExportRequest {
        output: output.clone(),
        ..request.clone()
    };
    BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence(project, sequence_id, &request)?;
    let early = corner(ffmpeg, &output, 0.62)?;
    let late = corner(ffmpeg, &output, 1.28)?;
    assert!(
        early > late + 5.0 && mean_rgb(ffmpeg, &output, 1.28)?[1] > 20.0,
        "animated sides should darken throughout the dissolve: {early} -> {late}"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn tone_lifts_shadows_and_crushes_blacks_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-tone-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("dark.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0x404040:s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let tone = |shadows, blacks| {
        vec![VideoEffect::new(VideoEffectKind::Tone {
            highlights: 0.0,
            shadows,
            whites: 0.0,
            blacks,
        })]
    };
    project.set_clip_effects(ids[0], Vec::new());
    project.set_clip_effects(ids[1], tone(1.0, 0.0));
    project.set_clip_effects(ids[2], tone(0.0, -1.0));
    project.set_clip_effects(ids[3], Vec::new());
    project.validate()?;
    let output = folder.join("tone.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let level = |seconds| -> TestResult<f64> { Ok(mean_rgb(&ffmpeg, &output, seconds)?[1]) };
    let (plain, lifted, crushed) = (level(0.5)?, level(1.5)?, level(2.5)?);
    assert!(
        lifted > plain + 15.0,
        "shadows +1 lifts dark grey: {lifted} vs {plain}"
    );
    assert!(
        crushed < plain - 15.0,
        "blacks -1 crushes it: {crushed} vs {plain}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn the_shaped_vignette_darkens_corners_and_survives_per_frame_segments() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-vignette-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("grey.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0xc0c0c0:s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let vignette = vec![VideoEffect::new(VideoEffectKind::ShapedVignette {
        amount: 0.8,
        midpoint: 0.4,
        roundness: 0.5,
        feather: 0.3,
    })];
    project.set_clip_effects(ids[0], Vec::new());
    project.set_clip_effects(ids[1], vignette.clone());
    // Keyframed amount: export renders this clip one frame per segment, and
    // each segment needs its own graph links.
    project.set_clip_effects(ids[2], vignette.clone());
    project.set_clip_keyframes(
        ids[2],
        [(0, 0.2), (29, 1.0)]
            .into_iter()
            .map(
                |(frame, value)| -> TestResult<prism_project::PropertyKeyframe> {
                    Ok(prism_project::PropertyKeyframe {
                        property: prism_project::AnimatedProperty::Effect {
                            effect: 0,
                            setting: 0,
                        },
                        time: RationalTime::new(frame, 30)?,
                        value,
                        interpolation: prism_project::KeyframeInterpolation::Linear,
                    })
                },
            )
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.set_clip_effects(ids[3], vignette);
    project.validate()?;
    let output = folder.join("vignette.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let plain_corner = corner(&ffmpeg, &output, 0.5)?;
    let vignetted_corner = corner(&ffmpeg, &output, 1.5)?;
    let centre = mean_rgb(&ffmpeg, &output, 1.5)?[1];
    assert!(
        vignetted_corner < plain_corner - 60.0,
        "the corner darkens: {vignetted_corner} vs {plain_corner}"
    );
    assert!(
        centre > vignetted_corner + 40.0,
        "the centre stays brighter: {centre}"
    );
    let (early, late) = (
        corner(&ffmpeg, &output, 2.0)?,
        corner(&ffmpeg, &output, 2.95)?,
    );
    assert!(
        late < early - 20.0,
        "keyframed amount grows: {early} then {late}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_lut_at_half_intensity_lands_halfway_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-lut-half-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("grey.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0x404040:s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let cube = folder.join("invert.cube");
    write_inverting_cube(&cube)?;
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let lut = prism_core::LutId::new();
    project.set_lut_path(lut, cube.to_string_lossy().into_owned());
    let at = |intensity| vec![VideoEffect::new(VideoEffectKind::Lut { lut, intensity })];
    project.set_clip_effects(ids[0], Vec::new());
    project.set_clip_effects(ids[1], at(0.5));
    project.set_clip_effects(ids[2], at(1.0));
    project.set_clip_effects(ids[3], Vec::new());
    project.validate()?;
    let output = folder.join("half.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let level = |seconds| -> TestResult<f64> { Ok(mean_rgb(&ffmpeg, &output, seconds)?[1]) };
    let (plain, half, full) = (level(0.5)?, level(1.5)?, level(2.5)?);
    assert!(full > plain + 100.0, "the LUT inverts: {full} vs {plain}");
    assert!(
        (half - f64::midpoint(plain, full)).abs() < 8.0,
        "half intensity lands halfway: {plain} {half} {full}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// The average red, green and blue (0 to 255) of a 40×40 patch at `x`, 70
/// of the frame at `seconds`.
fn patch_rgb(ffmpeg: &Path, file: &Path, seconds: f64, x: u32) -> TestResult<[f64; 3]> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("crop=40:40:{x}:70,format=rgb24"),
        ])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.len() != 40 * 40 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    let mut sums = [0.0; 3];
    for pixel in output.stdout.chunks_exact(3) {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += f64::from(*value);
        }
    }
    Ok(sums.map(|sum| sum / 1600.0))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn hue_saturation_desaturates_reds_and_leaves_blues_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-huesat-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("red-blue.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-filter_complex"])
        .arg("color=c=0xc03030:s=160x180:r=30:d=1[a];color=c=0x3030c0:s=160x180:r=30:d=1[b];[a][b]hstack")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let mut ranges = [prism_project::HueRange::NEUTRAL; 6];
    ranges[0].saturation = -1.0;
    for (index, id) in ids.iter().enumerate() {
        let effects = if index == 1 {
            vec![VideoEffect::new(VideoEffectKind::HueSaturation { ranges })]
        } else {
            Vec::new()
        };
        project.set_clip_effects(*id, effects);
    }
    project.validate()?;
    let output = folder.join("huesat.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let spread = |rgb: [f64; 3]| rgb[0].max(rgb[2]) - rgb[1];
    let (red_before, red_after) = (
        patch_rgb(&ffmpeg, &output, 0.5, 60)?,
        patch_rgb(&ffmpeg, &output, 1.5, 60)?,
    );
    let (blue_before, blue_after) = (
        patch_rgb(&ffmpeg, &output, 0.5, 220)?,
        patch_rgb(&ffmpeg, &output, 1.5, 220)?,
    );
    assert!(
        spread(red_after) < spread(red_before) - 40.0,
        "reds lose saturation: {red_before:?} -> {red_after:?}"
    );
    assert!(
        (spread(blue_after) - spread(blue_before)).abs() < 8.0,
        "blues stay: {blue_before:?} -> {blue_after:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn hsl_secondary_shifts_only_the_keyed_colour_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-secondary-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("red-blue.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-filter_complex"])
        .arg("color=c=0xcc3333:s=160x180:r=30:d=1[a];color=c=0x3030c0:s=160x180:r=30:d=1[b];[a][b]hstack")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    for (index, id) in ids.iter().enumerate() {
        let effects = if index == 1 {
            vec![VideoEffect::new(VideoEffectKind::HslSecondary {
                key: prism_project::SecondaryKey::DEFAULT,
                hue: 120.0,
                saturation: 0.0,
                brightness: 0.0,
            })]
        } else {
            Vec::new()
        };
        project.set_clip_effects(*id, effects);
    }
    project.validate()?;
    let output = folder.join("secondary.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let red = patch_rgb(&ffmpeg, &output, 1.5, 60)?;
    let (blue_before, blue_after) = (
        patch_rgb(&ffmpeg, &output, 0.5, 220)?,
        patch_rgb(&ffmpeg, &output, 1.5, 220)?,
    );
    assert!(red[1] > red[0] + 40.0, "the keyed red turns green: {red:?}");
    for (before, after) in blue_before.iter().zip(blue_after) {
        assert!(
            (before - after).abs() < 8.0,
            "blue stays: {blue_before:?} -> {blue_after:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn colour_match_gain_and_offset_reach_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-match-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("grey.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0x404040:s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    for (index, id) in ids.iter().enumerate() {
        let effects = if index == 1 {
            // Red doubled, green unchanged, blue offset down by a quarter.
            vec![VideoEffect::new(VideoEffectKind::ColourMatch {
                gain: [2.0, 1.0, 1.0],
                offset: [0.0, 0.0, -0.2],
            })]
        } else {
            Vec::new()
        };
        project.set_clip_effects(*id, effects);
    }
    project.validate()?;
    let output = folder.join("match.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    let (plain, matched) = (
        mean_rgb(&ffmpeg, &output, 0.5)?,
        mean_rgb(&ffmpeg, &output, 1.5)?,
    );
    assert!(
        (matched[0] - plain[0] * 2.0).abs() < 8.0,
        "red doubles: {plain:?} -> {matched:?}"
    );
    assert!(
        (matched[1] - plain[1]).abs() < 6.0,
        "green stays: {plain:?} -> {matched:?}"
    );
    assert!(
        matched[2] < plain[2] - 30.0,
        "blue drops: {plain:?} -> {matched:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn anti_flicker_softens_alternating_rows_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-flicker-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("lines.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=black:s=320x180:r=30:d=1,geq=lum='255*mod(Y\\,2)':cb=128:cr=128")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    let ids: Vec<ClipId> = project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks[0]
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    for (index, id) in ids.iter().enumerate() {
        let effects = if index == 1 {
            vec![VideoEffect::new(VideoEffectKind::AntiFlicker {
                amount: 1.0,
            })]
        } else {
            Vec::new()
        };
        project.set_clip_effects(*id, effects);
    }
    project.validate()?;
    let output = folder.join("flicker.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 8_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    // Mean absolute difference between vertically adjacent pixels.
    let row_contrast = |seconds: f64| -> TestResult<f64> {
        let frame = Command::new(&ffmpeg)
            .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
            .arg(&output)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "crop=160:90:80:45,format=gray",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()?
            .stdout;
        if frame.len() != 160 * 90 {
            return Err(format!("no frame at {seconds}s").into());
        }
        let total: f64 = frame
            .chunks_exact(160)
            .zip(frame.chunks_exact(160).skip(1))
            .flat_map(|(above, below)| above.iter().zip(below))
            .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
            .sum();
        Ok(total / (160.0 * 89.0))
    };
    let (plain, softened) = (row_contrast(0.5)?, row_contrast(1.5)?);
    assert!(
        softened < plain * 0.75,
        "rows soften: {plain} -> {softened}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

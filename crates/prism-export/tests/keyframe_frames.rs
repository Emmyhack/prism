//! A keyframed clip exports every frame of its length, as a still one does,
//! and its last frame shows the final keyframe's value; a keyframed
//! adjustment layer reaches every frame too (issue #522); and a keyframed
//! clip before a transition that starts between two frames keeps the
//! track in time (issue #550).
//! Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::TransitionId;
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    AnimatedProperty, Clip, ClipTransform, KeyframeInterpolation, MediaAsset, NORMAL_SPEED,
    Project, PropertyKeyframe, Sequence, SequenceCanvas, Track, TrackKind, Transition,
    TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// A project with one white clip `frames` thirtieths of a second long.
fn project(media: &Path, frames: i64) -> TestResult<(Project, SequenceId, ClipId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Keyframe frames");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let clip = Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::new(frames, 30)?,
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    };
    let clip_id = clip.id;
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
                clips: vec![clip],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(160, 90)?)?;
    Ok((project, sequence_id, clip_id))
}

fn export(
    ffmpeg: &Path,
    ffprobe: &Path,
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
) -> TestResult {
    let request = SequenceMp4ExportRequest {
        width: 160,
        height: 90,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 128,
        output: output.to_path_buf(),
    };
    BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_control(
        project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    Ok(())
}

/// The number of video frames in `file`, decoded and counted.
fn frame_count(ffprobe: &Path, file: &Path) -> TestResult<u64> {
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-count_frames"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?.trim().parse()?)
}

/// Mean grey level of every frame in `file`, in order.
fn frame_levels(ffmpeg: &Path, file: &Path) -> TestResult<Vec<f64>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vf", "scale=16:9,format=gray", "-f", "rawvideo", "-"])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(16 * 9)
        .map(|frame| frame.iter().map(|value| f64::from(*value)).sum::<f64>() / 144.0)
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_keyframed_clip_exports_every_frame_of_its_length() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-keyframe-frames-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("white.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=white:s=160x90:r=30:d=2")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    // 0.9 s: not a whole number of seconds.
    let frames = 27;
    let (mut project, sequence_id, clip_id) = project(&media, frames)?;
    let still = folder.join("still.mp4");
    export(&ffmpeg, &ffprobe, &project, sequence_id, &still)?;
    assert_eq!(
        frame_count(&ffprobe, &still)?,
        27,
        "the clip without keyframes"
    );

    // Opacity falls from 1 on the first frame to 0 on the last.
    project.set_clip_keyframes(
        clip_id,
        [(0, 1.0), (frames - 1, 0.0)]
            .into_iter()
            .map(|(frame, value)| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: RationalTime::new(frame, 30)?,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.validate()?;
    let keyed = folder.join("keyed.mp4");
    export(&ffmpeg, &ffprobe, &project, sequence_id, &keyed)?;
    assert_eq!(frame_count(&ffprobe, &keyed)?, 27, "the keyframed clip");
    let levels = frame_levels(&ffmpeg, &keyed)?;
    let (first, last) = (levels[0], levels[levels.len() - 1]);
    assert!(
        first > 230.0,
        "the first frame is fully opaque white: {first}"
    );
    assert!(
        last < 25.0,
        "the last frame shows the final keyframe (transparent over black): {last}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// Mean colourfulness (|R-G| + |G-B|) of every frame in `file`, in order.
fn frame_colour(ffmpeg: &Path, file: &Path) -> TestResult<Vec<f64>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vf", "scale=16:9,format=rgb24", "-f", "rawvideo", "-"])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(16 * 9 * 3)
        .map(|frame| {
            frame
                .chunks_exact(3)
                .map(|pixel| {
                    let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f64::from);
                    (red - green).abs() + (green - blue).abs()
                })
                .sum::<f64>()
                / 144.0
        })
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_keyframed_adjustment_layer_reaches_every_frame() -> TestResult {
    use prism_commands::{Command as Edit, CommandEngine};
    use prism_project::{VideoEffect, VideoEffectKind};
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-keyframe-adjust-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let red = folder.join("red.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=red:s=160x90:r=30:d=2")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(&red)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    // Red on V1; over it, for the same 0.9 s, an adjustment layer with
    // Black & White whose opacity is keyframed (at 1 throughout), so it is
    // exported as one window per frame.
    let mut project = Project::new("Keyframed adjustment");
    let (red_id, layer, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let (tracks, adjustment) = ([TrackId::new(), TrackId::new()], ClipId::new());
    let length = RationalTime::new(27, 30)?;
    let mut edits = vec![
        Edit::ImportMedia {
            id: red_id,
            source_path: red.to_string_lossy().into_owned(),
        },
        Edit::AddAdjustmentLayer { id: layer },
        Edit::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for id in tracks {
        edits.push(Edit::CreateTrack {
            sequence_id,
            id,
            kind: TrackKind::Video,
        });
    }
    for (track_id, id, media_id) in [
        (tracks[0], ClipId::new(), red_id),
        (tracks[1], adjustment, layer),
    ] {
        edits.push(Edit::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: length,
        });
    }
    edits.push(Edit::SetClipEffects {
        sequence_id,
        track_id: tracks[1],
        clip_id: adjustment,
        effects: vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
    });
    CommandEngine::execute_transaction(&mut project, "Build", edits)?;
    project.set_clip_keyframes(
        adjustment,
        [0, 26]
            .into_iter()
            .map(|frame| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: RationalTime::new(frame, 30)?,
                    value: 1.0,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(160, 90)?)?;
    project.validate()?;
    let output = folder.join("adjusted.mp4");
    export(&ffmpeg, &ffprobe, &project, sequence_id, &output)?;
    assert_eq!(frame_count(&ffprobe, &output)?, 27);
    let colour = frame_colour(&ffmpeg, &output)?;
    for (frame, value) in colour.iter().enumerate() {
        assert!(
            *value < 20.0,
            "frame {frame} is grey under the layer: {value}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// White for 1.5 s with keyframes, then black, with a half-second dissolve
/// centred on the cut: it starts at 1.25 s, between two frames, so the
/// keyframed clip's last piece before it is half a frame long.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_keyframed_clip_before_a_transition_between_frames_keeps_the_track_in_time() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder =
        std::env::temp_dir().join(format!("prism-keyframe-transition-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (white, black) = (folder.join("white.mp4"), folder.join("black.mp4"));
    for (colour, path) in [("white", &white), ("black", &black)] {
        let status = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c={colour}:s=160x90:r=30:d=3"))
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(path)
            .status()?;
        if !status.success() {
            return Err("could not generate the sources".into());
        }
    }
    let (mut project, sequence_id, outgoing) = project(&white, 45)?;
    let black_id = MediaAssetId::new();
    project.media.insert(
        black_id,
        MediaAsset {
            id: black_id,
            source_path: black.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let incoming = Clip {
        id: ClipId::new(),
        media_id: black_id,
        timeline_start: RationalTime::new(3, 2)?,
        source_start: RationalTime::new(1, 2)?,
        source_duration: RationalTime::new(3, 2)?,
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    };
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?;
    sequence.transitions.push(Transition {
        id: TransitionId::new(),
        outgoing_clip: outgoing,
        incoming_clip: incoming.id,
        duration: RationalTime::new(1, 2)?,
        alignment: TransitionAlignment::Centered,
        kind: TransitionKind::Dissolve,
    });
    sequence.tracks[0].clips.push(incoming);
    // Keyframes that keep it opaque: the clip is still exported a piece
    // per frame.
    project.set_clip_keyframes(
        outgoing,
        [0, 44]
            .into_iter()
            .map(|frame| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: RationalTime::new(frame, 30)?,
                    value: 1.0,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    project.validate()?;
    let output = folder.join("keyed.mp4");
    export(&ffmpeg, &ffprobe, &project, sequence_id, &output)?;
    assert_eq!(frame_count(&ffprobe, &output)?, 90);
    let levels = frame_levels(&ffmpeg, &output)?;
    assert!(
        levels[36] > 230.0,
        "white before the dissolve: {}",
        levels[36]
    );
    // Halfway through the dissolve, at 1.5 s, it is half and half.
    assert!(
        (90.0..170.0).contains(&levels[45]),
        "half white at 1.5 s: {}",
        levels[45]
    );
    // From 1.8 s the dissolve is over and only the black clip shows.
    for (frame, level) in levels.iter().enumerate().skip(54) {
        assert!(*level < 25.0, "frame {frame} is black: {level}");
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

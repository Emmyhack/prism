//! Wipe, Push, Slide, Iris, Clock Wipe and Dip to Colour export as the
//! Program monitor draws them: each frame matches
//! `prism_render::mix_transition` run on the same source pictures
//! (`docs/QUESTIONS.md`, "Wipe, push and slide transitions" and "Iris and
//! clock wipes"). Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, Track, TrackKind,
    Transition, TransitionAlignment, TransitionDirection, TransitionKind, TransitionSettings,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SIZE: (usize, usize) = (320, 180);

/// A 4 s picture drawn by the lavfi `source`.
fn source(ffmpeg: &Path, folder: &Path, name: &str, source: &str) -> TestResult<PathBuf> {
    let path = folder.join(format!("{name}.mp4"));
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(source)
        .args([
            "-t", "4", "-c:v", "libx264", "-crf", "1", "-pix_fmt", "yuv444p",
        ])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err(format!("could not generate {name}").into());
    }
    Ok(path)
}

/// Frame `index` of `file` as RGBA.
fn frame(ffmpeg: &Path, file: &Path, index: u32) -> TestResult<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vf", &format!("select=eq(n\\,{index})"), "-frames:v", "1"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()?;
    if output.stdout.len() != SIZE.0 * SIZE.1 * 4 {
        return Err(format!("no frame {index} in {}", file.display()).into());
    }
    Ok(output.stdout)
}

fn clip(id: ClipId, media_id: MediaAssetId, start: i64, source_start: i64) -> Clip {
    Clip {
        speed: prism_project::NORMAL_SPEED,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::from_integer(source_start),
        source_duration: RationalTime::from_integer(2),
        transform: ClipTransform::default(),
    }
}

/// A gradient clip at 0 s and a picture clip at 2 s joined by a centred
/// one-second `kind` transition with `settings`: the window runs from 1.5 s
/// to 2.5 s.
fn project(
    media: [&Path; 2],
    (kind, settings): (TransitionKind, TransitionSettings),
) -> TestResult<(Project, SequenceId)> {
    let ids = [MediaAssetId::new(), MediaAssetId::new()];
    let (first, second, transition_id) = (ClipId::new(), ClipId::new(), TransitionId::new());
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Styles");
    for (id, path) in ids.into_iter().zip(media) {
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
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: vec![Transition {
                id: transition_id,
                outgoing_clip: first,
                incoming_clip: second,
                duration: RationalTime::from_integer(1),
                alignment: TransitionAlignment::Centered,
                kind,
            }],
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![clip(first, ids[0], 0, 0), clip(second, ids[1], 2, 1)],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_transition_settings(transition_id, settings);
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn moving_shaped_and_colour_dip_transitions_export_as_the_preview_draws_them() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-moves-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let gradient = source(
        &ffmpeg,
        &folder,
        "gradient",
        "color=c=black:size=320x180:rate=30,geq=r='X*255/W':g='Y*255/H':b=64",
    )?;
    let bars = source(&ffmpeg, &folder, "bars", "smptebars=size=320x180:rate=30")?;
    let outgoing = frame(&ffmpeg, &gradient, 0)?;
    let incoming = frame(&ffmpeg, &bars, 0)?;
    let towards = |direction, softness| TransitionSettings {
        direction,
        softness,
        ..TransitionSettings::default()
    };
    let soft = |softness| TransitionSettings {
        softness,
        ..TransitionSettings::default()
    };
    let styles = [
        (TransitionKind::Wipe, towards(TransitionDirection::Left, 0)),
        (TransitionKind::Wipe, towards(TransitionDirection::Down, 30)),
        (TransitionKind::Push, towards(TransitionDirection::Right, 0)),
        (TransitionKind::Push, towards(TransitionDirection::Up, 0)),
        (TransitionKind::Slide, towards(TransitionDirection::Left, 0)),
        (TransitionKind::Slide, towards(TransitionDirection::Down, 0)),
        (TransitionKind::IrisRound, soft(0)),
        (TransitionKind::IrisRound, soft(25)),
        (TransitionKind::IrisBox, soft(0)),
        (TransitionKind::IrisBox, soft(40)),
        (TransitionKind::ClockWipe, soft(0)),
        (TransitionKind::ClockWipe, soft(10)),
        (
            TransitionKind::DipToColour,
            TransitionSettings {
                colour: [20, 140, 200],
                ..TransitionSettings::default()
            },
        ),
    ];
    for (index, style) in styles.into_iter().enumerate() {
        let (project, sequence_id) = project([&gradient, &bars], style)?;
        let output = folder.join(format!("styled-{index}.mp4"));
        BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
            &project,
            sequence_id,
            &SequenceMp4ExportRequest {
                width: 320,
                height: 180,
                frame_rate: RationalTime::new(30, 1)?,
                video_bitrate_kbps: 8_000,
                audio_bitrate_kbps: 192,
                output: output.clone(),
            },
        )?;
        // Frame 54 is the window's tenth frame (it opens at frame 45).
        for (number, progress) in [(54, 0.3_f32), (66, 0.7)] {
            let exported = frame(&ffmpeg, &output, number)?;
            let mut expected = outgoing.clone();
            prism_render::mix_transition(
                &mut expected,
                &incoming,
                SIZE,
                progress,
                style.0,
                style.1,
            );
            let pixels = SIZE.0 * SIZE.1;
            let (mut total, mut far) = (0_u64, 0_usize);
            for (got, want) in exported.chunks(4).zip(expected.chunks(4)) {
                let difference: u64 = (0..3)
                    .map(|channel| u64::from(got[channel].abs_diff(want[channel])))
                    .sum();
                total += difference;
                far += usize::from(difference > 90);
            }
            let mean = f64::from(u32::try_from(total)?) / f64::from(u32::try_from(pixels * 3)?);
            assert!(
                // The export's 4:2:0 chroma blurs sharp colour edges by a
                // pixel; a transition drawn one frame off is 3% wrong.
                mean < 4.0 && far * 40 < pixels,
                "{style:?} at {progress}: mean difference {mean:.2}, {far} pixels far off"
            );
        }
    }
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

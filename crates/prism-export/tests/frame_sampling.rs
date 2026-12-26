//! Smooth slow motion (#565): a clip at a quarter speed exported with each
//! frame sampling, with the `FFmpeg` graph and on the GPU, matches `FFmpeg`
//! running the same filter over the whole source; a keyframed clip, which
//! the graph reads a frame at a time, matches too; and a dissolve between
//! blended clips is the same in both renderers. Opt-in: needs
//! `PRISM_FFMPEG`, `PRISM_FFPROBE` and a GPU.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_export::{
    BasicMp4Exporter, PictureRenderer, SequenceExportOptions, SequenceMp4ExportRequest,
};
use prism_project::{
    AnimatedProperty, Clip, ClipTransform, FrameSampling, KeyframeInterpolation, MediaAsset,
    Project, PropertyKeyframe, Sequence, SequenceCanvas, Track, TrackKind, Transition,
    TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const FRAME: usize = 320 * 180 * 3;
const BLEND: &str = "minterpolate=fps=30:mi_mode=blend";
const FLOW: &str = "minterpolate=fps=30:mi_mode=mci:mc_mode=aobmc:vsbmc=1";
const NEAREST: &str = "fps=30:round=near";

fn tools() -> TestResult<(PathBuf, PathBuf)> {
    let tool = |name: &str| -> TestResult<PathBuf> {
        Ok(PathBuf::from(
            std::env::var_os(name).ok_or(format!("{name} is not set"))?,
        ))
    };
    Ok((tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?))
}

fn folder() -> TestResult<PathBuf> {
    let folder = std::env::temp_dir().join(format!(
        "prism-frame-sampling-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&folder)?;
    Ok(folder)
}

/// Four seconds of moving test picture, stored losslessly so the
/// reference reads the same frames as the export.
fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("source.mp4");
    let status = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30",
        ])
        .args([
            "-t", "4", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p",
        ])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("the source was not made".into());
    }
    Ok(path)
}

/// Tenths of a second.
fn tenths(value: i64) -> TestResult<RationalTime> {
    Ok(RationalTime::new(value, 10)?)
}

/// A clip at a quarter speed: `source` tenths of source from
/// `source_start`, at `start` on the timeline.
fn slow(media_id: MediaAssetId, start: i64, source_start: i64, source: i64) -> TestResult<Clip> {
    Ok(Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: tenths(start)?,
        source_start: tenths(source_start)?,
        source_duration: tenths(source)?,
        speed: RationalTime::new(1, 4)?,
        transform: ClipTransform::default(),
    })
}

fn project(media: &Path, clips: Vec<Clip>) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (clips[0].media_id, SequenceId::new());
    let mut project = Project::new("Frame sampling");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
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
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.validate()?;
    Ok((project, sequence_id))
}

/// Exports with the graph or on the GPU and returns the frames.
fn export(
    (ffmpeg, ffprobe): (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    output: &Path,
    render_on_gpu: bool,
) -> TestResult<Vec<Vec<u8>>> {
    let done = BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_options(
        project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 20_000,
            audio_bitrate_kbps: 192,
            output: output.to_path_buf(),
        },
        &SequenceExportOptions {
            render_on_gpu,
            ..SequenceExportOptions::default()
        },
        None,
        |_| {},
    )?;
    let renderer = if render_on_gpu {
        PictureRenderer::Gpu
    } else {
        PictureRenderer::Ffmpeg
    };
    assert_eq!(done.picture, renderer);
    decode(ffmpeg, &["-i".as_ref(), output.as_os_str()], None)
}

fn decode(
    ffmpeg: &Path,
    input: &[&std::ffi::OsStr],
    filter: Option<&str>,
) -> TestResult<Vec<Vec<u8>>> {
    let mut command = Command::new(ffmpeg);
    command.args(["-v", "error"]).args(input);
    if let Some(filter) = filter {
        command.args(["-vf", filter]);
    }
    let output = command
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output
        .stdout
        .chunks_exact(FRAME)
        .map(<[u8]>::to_vec)
        .collect())
}

/// `FFmpeg` slowing the whole source to a quarter with `sampling`, from
/// source second 1 (timeline second 4), for two seconds.
fn reference(ffmpeg: &Path, source: &Path, sampling: &str) -> TestResult<Vec<Vec<u8>>> {
    decode(
        ffmpeg,
        &["-i".as_ref(), source.as_os_str()],
        Some(&format!(
            "setpts=PTS*4,{sampling},trim=start=4:duration=2,setpts=PTS-STARTPTS"
        )),
    )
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

fn worst(expected: &[Vec<u8>], actual: &[Vec<u8>]) -> f64 {
    assert_eq!(expected.len(), actual.len(), "the same number of frames");
    expected
        .iter()
        .zip(actual)
        .map(|(expected, actual)| mean_difference(expected, actual))
        .fold(0.0, f64::max)
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn each_frame_sampling_matches_ffmpeg_on_the_whole_source() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let folder = folder()?;
    let media = source(&ffmpeg, &folder)?;
    let clip = slow(MediaAssetId::new(), 0, 10, 5)?;
    let clip_id = clip.id;
    let (mut project, sequence_id) = project(&media, vec![clip])?;
    let mut exported = Vec::new();
    let mut floor = None;
    for (sampling, filter) in [
        (FrameSampling::Nearest, NEAREST),
        (FrameSampling::Blend, BLEND),
        (FrameSampling::OpticalFlow, FLOW),
    ] {
        project.set_clip_frame_sampling(clip_id, sampling);
        let expected = reference(&ffmpeg, &media, filter)?;
        assert_eq!(expected.len(), 60);
        for render_on_gpu in [false, true] {
            let output = folder.join(format!("{}-{render_on_gpu}.mp4", sampling.name()));
            let frames = export(
                (&ffmpeg, &ffprobe),
                (&project, sequence_id),
                &output,
                render_on_gpu,
            )?;
            let worst = worst(&expected, &frames);
            eprintln!(
                "{} on the GPU {render_on_gpu}: worst frame {worst:.2}",
                sampling.name()
            );
            // Encoding and the canvas's colour conversion set a floor: the
            // nearest frame, unchanged since before #565, sits on it.
            let floor = *floor.get_or_insert(worst);
            assert!(
                worst <= floor + 0.5,
                "{} differs by {worst:.2}, nearest by {floor:.2}",
                sampling.name()
            );
            if render_on_gpu {
                exported.push(frames);
            }
        }
    }
    // The settings change the picture: between source frames, blended and
    // flowed frames are new, and on a source frame all three agree.
    let (nearest, blend, flow) = (&exported[0], &exported[1], &exported[2]);
    assert!(mean_difference(&nearest[2], &blend[2]) > 2.0);
    assert!(mean_difference(&blend[2], &flow[2]) > 0.5);
    assert!(mean_difference(&nearest[4], &blend[4]) < 1.0);
    assert!(mean_difference(&nearest[4], &flow[4]) < 1.0);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// The graph reads a keyframed clip a frame at a time, each from its own
/// point in the source; it still matches the clip read whole.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn keyframed_clips_are_smooth_in_the_graph_export() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let folder = folder()?;
    let media = source(&ffmpeg, &folder)?;
    let clip = slow(MediaAssetId::new(), 0, 10, 5)?;
    let clip_id = clip.id;
    let (mut project, sequence_id) = project(&media, vec![clip])?;
    let mut whole = Vec::new();
    for sampling in [FrameSampling::Blend, FrameSampling::OpticalFlow] {
        project.set_clip_frame_sampling(clip_id, sampling);
        let output = folder.join(format!("whole-{}.mp4", sampling.name()));
        whole.push(export(
            (&ffmpeg, &ffprobe),
            (&project, sequence_id),
            &output,
            false,
        )?);
    }
    // Opacity stays at 1; the keyframes only make the clip keyframed.
    project.set_clip_keyframes(
        clip_id,
        [0, 15]
            .into_iter()
            .map(|tenths_in| -> TestResult<PropertyKeyframe> {
                Ok(PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: tenths(tenths_in)?,
                    value: 1.0,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect::<TestResult<Vec<_>>>()?,
    );
    for (sampling, whole) in [FrameSampling::Blend, FrameSampling::OpticalFlow]
        .into_iter()
        .zip(&whole)
    {
        project.set_clip_frame_sampling(clip_id, sampling);
        project.validate()?;
        let output = folder.join(format!("keyed-{}.mp4", sampling.name()));
        let frames = export((&ffmpeg, &ffprobe), (&project, sequence_id), &output, false)?;
        let worst = worst(whole, &frames);
        eprintln!("keyframed {}: worst frame {worst:.2}", sampling.name());
        assert!(
            worst <= 0.5,
            "keyframed {} differs by {worst:.2}",
            sampling.name()
        );
    }
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// A dissolve between a blended and a flowed clip: each side is trimmed to
/// its length after sampling, so the export keeps its length, and both
/// renderers agree.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and a GPU"]
fn a_dissolve_between_blended_clips_is_the_same_in_both_renderers() -> TestResult {
    let (ffmpeg, ffprobe) = tools()?;
    let folder = folder()?;
    let media = source(&ffmpeg, &folder)?;
    let media_id = MediaAssetId::new();
    let outgoing = slow(media_id, 0, 10, 5)?;
    let incoming = slow(media_id, 20, 25, 5)?;
    let (outgoing_id, incoming_id) = (outgoing.id, incoming.id);
    let (mut project, sequence_id) = project(&media, vec![outgoing, incoming])?;
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .transitions
        .push(Transition {
            id: TransitionId::new(),
            outgoing_clip: outgoing_id,
            incoming_clip: incoming_id,
            duration: tenths(6)?,
            alignment: TransitionAlignment::Centered,
            kind: TransitionKind::Dissolve,
        });
    project.set_clip_frame_sampling(outgoing_id, FrameSampling::Blend);
    project.set_clip_frame_sampling(incoming_id, FrameSampling::OpticalFlow);
    project.validate()?;
    let graph = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &folder.join("graph.mp4"),
        false,
    )?;
    let gpu = export(
        (&ffmpeg, &ffprobe),
        (&project, sequence_id),
        &folder.join("gpu.mp4"),
        true,
    )?;
    assert_eq!(graph.len(), 120, "four seconds");
    let worst = worst(&graph, &gpu);
    eprintln!("dissolve between smooth clips: worst frame {worst:.2}");
    // The dissolve itself differs by up to 2.4 between the renderers on
    // this source with nearest frames too.
    assert!(worst <= 3.0, "the renderers differ by {worst:.2}");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

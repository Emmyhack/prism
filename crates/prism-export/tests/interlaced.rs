//! Opt-in checks that interlaced sources are deinterlaced
//! (`docs/QUESTIONS.md`, "Interlaced sources (#624)"): an upper-field-first
//! source of a bar moving between fields, which combs its edges when the
//! fields are woven, exports with no combing, while a progressive source of
//! fine lines keeps them.

use prism_commands::{Command, CommandEngine};
use prism_core::{MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceExportOptions, SequenceMp4ExportRequest};
use prism_media::{FfprobeInspector, FieldOrder, StreamKind};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Two seconds of 720×576: interlaced at 25 frames a second, a white bar
/// moving 24 pixels each field; or progressive, alternating white and black
/// lines.
fn make(ffmpeg: &Path, output: &Path, interlaced: bool) -> TestResult {
    let picture = if interlaced {
        "color=c=black:s=720x288:r=50:d=2,format=yuv420p,\
         geq=lum='if(between(X\\,mod(24*N\\,480)\\,mod(24*N\\,480)+200)\\,235\\,16)':cb=128:cr=128,\
         weave=first_field=top,setfield=tff"
    } else {
        "color=c=white:s=720x576:r=25:d=2,format=yuv420p,\
         geq=lum='if(mod(Y\\,2)\\,16\\,235)':cb=128:cr=128"
    };
    let mut command = Process::new(ffmpeg);
    command
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", picture])
        .args([
            "-c:v",
            "mpeg2video",
            "-b:v",
            "12M",
            "-maxrate",
            "12M",
            "-bufsize",
            "4M",
        ]);
    if interlaced {
        command.args(["-flags", "+ilme+ildct"]);
    }
    if !command.arg(output).status()?.success() {
        return Err("ffmpeg could not make the source".into());
    }
    Ok(())
}

fn project(path: &Path) -> TestResult<(Project, SequenceId)> {
    let mut project = Project::new("Fields");
    let (media_id, sequence_id, track_id) =
        (MediaAssetId::new(), SequenceId::new(), TrackId::new());
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: path.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: prism_core::ClipId::new(),
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            },
        ],
    )?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(720, 576)?)?;
    Ok((project, sequence_id))
}

/// The mean difference between vertically neighbouring pixels of the frame
/// one second in: large for combing or fine lines, near zero for a bar
/// with clean edges.
fn comb(ffmpeg: &Path, file: &Path) -> TestResult<f64> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", "1", "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    let width = 720;
    let frame = output.stdout;
    if frame.len() != width * 576 {
        return Err(format!("ffmpeg decoded {} bytes, not a frame", frame.len()).into());
    }
    let rows: Vec<&[u8]> = frame.chunks(width).collect();
    let total: u64 = rows
        .windows(2)
        .flat_map(|pair| pair[0].iter().zip(pair[1]))
        .map(|(above, below)| u64::from(above.abs_diff(*below)))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    Ok(total as f64 / (width * (rows.len() - 1)) as f64)
}

fn export(ffmpeg: &Path, ffprobe: &Path, source: &Path, output: &Path) -> TestResult {
    export_as(ffmpeg, ffprobe, (source, None), output)
}

/// Exports `source`, its field order set by hand to `order` when given
/// (Interpret Footage, #652).
fn export_as(
    ffmpeg: &Path,
    ffprobe: &Path,
    (source, order): (&Path, Option<prism_project::MediaFieldOrder>),
    output: &Path,
) -> TestResult {
    let (mut project, sequence_id) = project(source)?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    CommandEngine::execute(
        &mut project,
        Command::SetMediaFieldOrder {
            media_id,
            field_order: order,
        },
    )?;
    BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_options(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 720,
            height: 576,
            frame_rate: RationalTime::new(25, 1)?,
            video_bitrate_kbps: 20_000,
            audio_bitrate_kbps: 128,
            output: output.to_path_buf(),
        },
        &SequenceExportOptions::default(),
        None,
        |_| {},
    )?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn interlaced_sources_export_as_whole_frames_and_progressive_ones_keep_their_lines() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let folder = std::env::temp_dir().join(format!("prism-interlaced-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let (interlaced, progressive) = (folder.join("fields.mpg"), folder.join("lines.mpg"));
    make(&ffmpeg, &interlaced, true)?;
    make(&ffmpeg, &progressive, false)?;

    let order = |path: &Path| -> TestResult<Option<FieldOrder>> {
        Ok(FfprobeInspector::new(&ffprobe)
            .inspect(path)?
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Video(video) => video.field_order,
                _ => None,
            }))
    };
    assert_eq!(order(&interlaced)?, Some(FieldOrder::UpperFirst));
    assert_ne!(order(&progressive)?, Some(FieldOrder::UpperFirst));
    // Woven, the bar's edges comb.
    let woven = comb(&ffmpeg, &interlaced)?;
    assert!(woven > 10.0, "the source combs: {woven}");

    let output = folder.join("bar.mp4");
    export(&ffmpeg, &ffprobe, &interlaced, &output)?;
    let exported = comb(&ffmpeg, &output)?;
    assert!(
        exported < 2.0,
        "combing remains: {exported} (woven {woven})"
    );

    let lined = folder.join("lined.mp4");
    export(&ffmpeg, &ffprobe, &progressive, &lined)?;
    let kept = comb(&ffmpeg, &lined)?;
    assert!(kept > 100.0, "progressive lines are kept: {kept}");

    fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn interpret_footage_overrides_what_the_file_says() -> TestResult {
    use prism_project::MediaFieldOrder;
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let folder = std::env::temp_dir().join(format!("prism-interpret-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let interlaced = folder.join("fields.mpg");
    make(&ffmpeg, &interlaced, true)?;

    // Interlaced footage read as Progressive is left woven: it combs.
    let woven = folder.join("woven.mp4");
    export_as(
        &ffmpeg,
        &ffprobe,
        (&interlaced, Some(MediaFieldOrder::Progressive)),
        &woven,
    )?;
    let combing = comb(&ffmpeg, &woven)?;
    assert!(
        combing > 10.0,
        "read as progressive, it still combs: {combing}"
    );

    // Interlaced footage whose file says progressive combs as the file
    // says, and comes out clean read as Upper Field First.
    let mislabelled = folder.join("mislabelled.mpg");
    let status = Process::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(
            "color=c=black:s=720x288:r=50:d=2,format=yuv420p,\
             geq=lum='if(between(X\\,mod(24*N\\,480)\\,mod(24*N\\,480)+200)\\,235\\,16)':cb=128:cr=128,\
             weave=first_field=top,setfield=prog",
        )
        .args(["-c:v", "mpeg2video", "-b:v", "12M", "-maxrate", "12M", "-bufsize", "4M"])
        .arg(&mislabelled)
        .status()?;
    assert!(
        status.success(),
        "ffmpeg could not make the mislabelled source"
    );
    let as_file = folder.join("as-file.mp4");
    export_as(&ffmpeg, &ffprobe, (&mislabelled, None), &as_file)?;
    let combed = comb(&ffmpeg, &as_file)?;
    assert!(combed > 10.0, "as the file says, it combs: {combed}");
    let fixed = folder.join("fixed.mp4");
    export_as(
        &ffmpeg,
        &ffprobe,
        (&mislabelled, Some(MediaFieldOrder::UpperFirst)),
        &fixed,
    )?;
    let clean_fixed = comb(&ffmpeg, &fixed)?;
    assert!(
        clean_fixed < 2.0,
        "read as upper field first, it is clean: {clean_fixed}"
    );

    // Back to As in File: the file's own order again.
    let own = folder.join("own.mp4");
    export_as(&ffmpeg, &ffprobe, (&interlaced, None), &own)?;
    let clean = comb(&ffmpeg, &own)?;
    assert!(clean < 2.0, "as in file, deinterlaced again: {clean}");
    fs::remove_dir_all(&folder)?;
    Ok(())
}

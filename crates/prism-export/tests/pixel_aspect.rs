//! Opt-in checks that non-square pixels are made square
//! (`docs/QUESTIONS.md`, "Pixel aspect ratio (#656)"): an HDV-shaped
//! source, 1440×1080 at 4:3 pixels, fills a 1920×1080 frame, and a source
//! read as 2:1 pixels in Interpret Footage is widened, while As in File
//! leaves it as the file says.

use prism_commands::{Command, CommandEngine};
use prism_core::{MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceExportOptions, SequenceMp4ExportRequest};
use prism_media::{FfprobeInspector, PixelAspect, StreamKind};
use prism_project::{MediaPixelAspect, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Two seconds of black `width`×1080 with a white box half as wide and
/// half as tall in the middle, its pixels `sar` wide.
fn make(ffmpeg: &Path, output: &Path, width: u32, sar: &str) -> TestResult {
    let picture = format!(
        "color=c=black:s={width}x1080:r=25:d=2,drawbox=x={}:y=270:w={}:h=540:c=white:t=fill,setsar={sar},format=yuv420p",
        width / 4,
        width / 2
    );
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &picture])
        .args([
            "-c:v",
            "mpeg2video",
            "-b:v",
            "20M",
            "-maxrate",
            "20M",
            "-bufsize",
            "8M",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the source".into());
    }
    Ok(())
}

/// Exports `source` to 1920×1080, its pixel aspect set by hand to `aspect`
/// when given.
fn export_as(
    ffmpeg: &Path,
    ffprobe: &Path,
    (source, aspect): (&Path, Option<MediaPixelAspect>),
    output: &Path,
) -> TestResult {
    let mut project = Project::new("Pixels");
    let (media_id, sequence_id, track_id) =
        (MediaAssetId::new(), SequenceId::new(), TrackId::new());
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: source.to_string_lossy().into_owned(),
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
            Command::SetMediaPixelAspect {
                media_id,
                pixel_aspect: aspect,
            },
        ],
    )?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;
    BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_options(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 1920,
            height: 1080,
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

/// How many pixels of the middle row of the frame one second in are
/// white: the box's width.
fn box_width(ffmpeg: &Path, file: &Path) -> TestResult<usize> {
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
    if output.stdout.len() != WIDTH * HEIGHT {
        return Err(format!("ffmpeg decoded {} bytes, not a frame", output.stdout.len()).into());
    }
    let row = &output.stdout[WIDTH * (HEIGHT / 2)..WIDTH * (HEIGHT / 2 + 1)];
    Ok(row.iter().filter(|&&luma| luma > 128).count())
}

fn near(width: usize, expected: usize) -> bool {
    width.abs_diff(expected) <= 8
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn non_square_pixels_are_made_square_and_interpret_footage_overrides_them() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let folder = std::env::temp_dir().join(format!("prism-pixel-aspect-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;

    // HDV: 1440 stored pixels at 4:3 show as 1920, so the 720-pixel box
    // is 960 wide in the frame.
    let hdv = folder.join("hdv.mpg");
    make(&ffmpeg, &hdv, 1440, "4/3")?;
    let aspect = FfprobeInspector::new(&ffprobe)
        .inspect(&hdv)?
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => video.pixel_aspect,
            _ => None,
        });
    assert_eq!(aspect, PixelAspect::new(4, 3), "the file says 4:3 pixels");
    let exported = folder.join("hdv.mp4");
    export_as(&ffmpeg, &ffprobe, (&hdv, None), &exported)?;
    let width = box_width(&ffmpeg, &exported)?;
    assert!(
        near(width, 960),
        "HDV's box is 960 wide, not squeezed: {width}"
    );

    // Square pixels read as 2:1 widen 960 stored pixels to 1920.
    let square = folder.join("square.mpg");
    make(&ffmpeg, &square, 960, "1")?;
    let as_file = folder.join("as-file.mp4");
    export_as(&ffmpeg, &ffprobe, (&square, None), &as_file)?;
    let width = box_width(&ffmpeg, &as_file)?;
    assert!(near(width, 480), "as in file, square pixels: {width}");
    let widened = folder.join("widened.mp4");
    export_as(
        &ffmpeg,
        &ffprobe,
        (&square, MediaPixelAspect::new(2, 1)),
        &widened,
    )?;
    let width = box_width(&ffmpeg, &widened)?;
    assert!(near(width, 960), "read as 2:1 pixels, it widens: {width}");

    // HDV read as square pixels is squeezed, as the old behaviour was.
    let squeezed = folder.join("squeezed.mp4");
    export_as(
        &ffmpeg,
        &ffprobe,
        (&hdv, MediaPixelAspect::new(1, 1)),
        &squeezed,
    )?;
    let width = box_width(&ffmpeg, &squeezed)?;
    assert!(near(width, 720), "read as square, HDV is squeezed: {width}");
    fs::remove_dir_all(&folder)?;
    Ok(())
}

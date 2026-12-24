//! Numbered image sequences render to one movie (`docs/QUESTIONS.md`,
//! "Image sequences"). Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! Twelve half-transparent PNG frames, each a different grey, played at
//! 24 fps, must give a half-second movie of twelve frames in order, with
//! the transparency kept. An EXR run is read too.

use prism_media::{
    FfmpegImageSequenceRenderer, FfprobeInspector, ImageSequenceRequest, StreamKind,
    find_image_sequence,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Writes `count` frames named `frame_0101.<extension>` onwards, frame `n`
/// grey level `20 * n`, half transparent.
fn frames(ffmpeg: &Path, folder: &Path, extension: &str, count: u8) -> TestResult {
    for index in 0..count {
        let level = 20 * u32::from(index);
        let status = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "color=c=0x{level:02x}{level:02x}{level:02x}@0.5:s=64x36,format=rgba"
            ))
            .args(["-frames:v", "1"])
            .args(if extension == "exr" {
                vec!["-pix_fmt", "gbrapf32le"]
            } else {
                vec![]
            })
            .arg(folder.join(format!("frame_{:04}.{extension}", 101 + u32::from(index))))
            .status()?;
        if !status.success() {
            return Err(format!("could not write frame {index}").into());
        }
    }
    Ok(())
}

/// The grey level and alpha of every frame of `movie`, in order.
fn levels(ffmpeg: &Path, movie: &Path) -> TestResult<Vec<(u8, u8)>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(movie)
        .args(["-vf", "scale=1:1,format=rgba", "-f", "rawvideo", "-"])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(4)
        .map(|pixel| (pixel[1], pixel[3]))
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_numbered_run_becomes_one_movie_at_the_chosen_rate() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-image-sequence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    frames(&ffmpeg, &folder, "png", 12)?;
    // Picked from the middle, the whole run is found.
    let sequence = find_image_sequence(&folder.join("frame_0106.png"))?;
    assert_eq!((sequence.first, sequence.count), (101, 12));
    let request = ImageSequenceRequest {
        sequence,
        rate: RationalTime::from_integer(24),
        output: folder.join("frames.mov"),
    };
    let renderer = FfmpegImageSequenceRenderer::new(&ffmpeg);
    renderer.render(&request, &AtomicBool::new(false))?;
    let metadata = FfprobeInspector::new(&ffprobe).inspect(&request.output)?;
    assert_eq!(metadata.duration, Some(RationalTime::new(1, 2)?));
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video.clone()),
            _ => None,
        })
        .ok_or("no picture")?;
    assert_eq!(
        video.average_frame_rate,
        Some(RationalTime::from_integer(24))
    );
    // ProRes 4444 carries alpha (it decodes as 12-bit).
    assert!(
        video
            .pixel_format
            .as_deref()
            .is_some_and(|format| format.starts_with("yuva444")),
        "{:?}",
        video.pixel_format
    );
    let seen = levels(&ffmpeg, &request.output)?;
    assert_eq!(seen.len(), 12, "every picture, once");
    for (index, (grey, alpha)) in seen.iter().enumerate() {
        let expected = 20 * u8::try_from(index)?;
        assert!(
            grey.abs_diff(expected) <= 3,
            "frame {index} is picture {index}: {grey} against {expected}"
        );
        assert!(
            alpha.abs_diff(128) <= 3,
            "frame {index} keeps its transparency: {alpha}"
        );
    }
    // Never over an existing file.
    assert!(renderer.render(&request, &AtomicBool::new(false)).is_err());

    // EXR pictures are read the same way.
    let exr = folder.join("exr");
    std::fs::create_dir_all(&exr)?;
    frames(&ffmpeg, &exr, "exr", 3)?;
    let request = ImageSequenceRequest {
        sequence: find_image_sequence(&exr.join("frame_0101.exr"))?,
        rate: RationalTime::from_integer(30),
        output: exr.join("frames.mov"),
    };
    renderer.render(&request, &AtomicBool::new(false))?;
    assert_eq!(levels(&ffmpeg, &request.output)?.len(), 3);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

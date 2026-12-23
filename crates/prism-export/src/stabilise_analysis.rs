//! Stabilise analysis (`docs/QUESTIONS.md`, "Stabilise"): a source is
//! decoded small and grey at its own frame rate and each frame measured
//! against the one before with Prism's block matching, giving its camera
//! path. No GPL filter is used (ADR-012).

use super::{ExportCancellation, ExportError};
use prism_effects::GrayFrame;
use prism_effects::stabilise::{FrameMotion, camera_path, estimate_motion};
use prism_media::{FfprobeInspector, MediaProcessControl, StreamKind};
use prism_project::{MAX_ANALYSED_FRAMES, StabilisationAnalysis};
use prism_timeline::RationalTime;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// The analysed picture's longer side in pixels.
const LONG_SIDE: u32 = 320;

/// The analysed size for a picture shown `width` × `height`: the longer
/// side [`LONG_SIDE`], the shorter in proportion, even, at least 64 × 48.
fn analysed_size(width: u32, height: u32) -> (u32, u32) {
    let short = |long: u32, short: u32| {
        let scaled = u64::from(LONG_SIDE) * u64::from(short) / u64::from(long.max(1));
        u32::try_from(scaled / 2 * 2).unwrap_or(LONG_SIDE)
    };
    if width >= height {
        (LONG_SIDE, short(width, height).max(48))
    } else {
        (short(height, width).max(64), LONG_SIDE)
    }
}

/// A picture's size as shown, frame rate and length.
type Picture = ((u32, u32), RationalTime, Option<RationalTime>);

/// The source's picture as shown (turned by its rotation tag), its frame
/// rate and its length, if known.
fn picture(ffprobe: &Path, source: &Path) -> Result<Picture, ExportError> {
    let metadata = FfprobeInspector::new(ffprobe).inspect(source)?;
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video.clone()),
            _ => None,
        })
        .ok_or_else(|| ExportError::Stabilise("the source has no picture".to_owned()))?;
    let (Some(width), Some(height)) = (video.width, video.height) else {
        return Err(ExportError::Stabilise(
            "the source's picture size is unknown".to_owned(),
        ));
    };
    let turned = video
        .rotation_degrees
        .is_some_and(|degrees| degrees.rem_euclid(180) == 90);
    let rate = video
        .nominal_frame_rate
        .or(video.average_frame_rate)
        .filter(|rate| rate.is_positive())
        .ok_or_else(|| ExportError::Stabilise("the source's frame rate is unknown".to_owned()))?;
    let size = if turned {
        (height, width)
    } else {
        (width, height)
    };
    Ok((size, rate, metadata.duration))
}

/// Analyses `source` with `tools` (`FFmpeg`, `ffprobe`), reporting the
/// fraction done to `progress` now and then. With a `cache` folder, an
/// analysis of the same file (by fingerprint) is read from it instead, and
/// a new one is written to it.
///
/// # Errors
///
/// Returns [`ExportError::InvalidSource`] for a missing file,
/// [`ExportError::Cancelled`] when cancelled, and
/// [`ExportError::Stabilise`] for a source with no usable picture or a
/// decode that fails.
pub fn analyse_stabilisation(
    tools: (&Path, &Path),
    source: &Path,
    cache: Option<&Path>,
    cancellation: Option<&ExportCancellation>,
    mut progress: impl FnMut(f32),
) -> Result<StabilisationAnalysis, ExportError> {
    if !source.is_file() {
        return Err(ExportError::InvalidSource(source.to_path_buf()));
    }
    let idle = AtomicBool::new(false);
    let cancelled = cancellation.map_or(&idle, ExportCancellation::flag);
    let fingerprint = prism_media::fingerprint_with_control(
        source,
        MediaProcessControl {
            timeout: Duration::from_secs(3600),
            cancelled,
        },
    )
    .map_err(|error| match error {
        prism_media::MediaError::OperationCancelled => ExportError::Cancelled,
        other => ExportError::Probe(other),
    })?;
    let source_fingerprint = format!("{}:{}", fingerprint.sha256, fingerprint.byte_length);
    let cached = cache.map(|folder| {
        folder.join(format!(
            "{}-{}.stabilise",
            fingerprint.sha256, fingerprint.byte_length
        ))
    });
    if let Some(found) = cached
        .as_deref()
        .and_then(|file| read_cached(file, &source_fingerprint))
    {
        progress(1.0);
        return Ok(found);
    }
    let ((width, height), rate, duration) = picture(tools.1, source)?;
    let (analysed_width, analysed_height) = analysed_size(width, height);
    let filter = format!(
        "fps={}/{},scale={analysed_width}:{analysed_height}:flags=area,format=gray",
        rate.value(),
        rate.timescale()
    );
    let size = (analysed_width as usize, analysed_height as usize);
    let expected = duration.map(|duration| duration.as_seconds_f64() * rate.as_seconds_f64());
    let motions = measure(
        tools.0,
        source,
        &filter,
        size,
        expected,
        cancelled,
        &mut progress,
    )?;
    progress(1.0);
    let frame_duration = RationalTime::new(
        i64::from(rate.timescale()),
        u32::try_from(rate.value())
            .map_err(|_| ExportError::Stabilise("the frame rate is out of range".to_owned()))?,
    )
    .map_err(|error| ExportError::Stabilise(error.to_string()))?;
    let analysis = StabilisationAnalysis {
        source_fingerprint,
        width: analysed_width,
        height: analysed_height,
        frame_duration,
        path: camera_path(&motions),
    };
    if let Some(file) = cached {
        // A cache that cannot be written only costs a later analysis.
        let _ = write_cached(&file, &analysis);
    }
    Ok(analysis)
}

/// Decodes `source` through `filter` into grey frames of `size` and
/// measures each against the one before; `expected` frames, when known,
/// for `progress`.
fn measure(
    ffmpeg: &Path,
    source: &Path,
    filter: &str,
    (columns, rows): (usize, usize),
    expected: Option<f64>,
    cancelled: &AtomicBool,
    progress: &mut impl FnMut(f32),
) -> Result<Vec<FrameMotion>, ExportError> {
    let failed = |error: prism_effects::TrackingError| ExportError::Stabilise(error.to_string());
    let mut child = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(source)
        .args([
            "-an", "-sn", "-dn", "-vf", filter, "-f", "rawvideo", "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| ExportError::Stabilise(format!("could not start FFmpeg: {error}")))?;
    let stop = |child: &mut std::process::Child, error: ExportError| {
        let _ = child.kill();
        let _ = child.wait();
        Err(error)
    };
    let Some(mut output) = child.stdout.take() else {
        return stop(
            &mut child,
            ExportError::Stabilise("FFmpeg gave no output".to_owned()),
        );
    };
    let mut previous: Option<Vec<u8>> = None;
    let mut motions = Vec::new();
    let mut frames = 0_usize;
    loop {
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return stop(&mut child, ExportError::Cancelled);
        }
        let mut frame = vec![0_u8; columns * rows];
        if output.read_exact(&mut frame).is_err() {
            break;
        }
        if let Some(previous) = &previous {
            motions.push(
                estimate_motion(
                    GrayFrame::new(columns, rows, previous).map_err(failed)?,
                    GrayFrame::new(columns, rows, &frame).map_err(failed)?,
                )
                .map_err(failed)?,
            );
        }
        previous = Some(frame);
        frames += 1;
        if frames >= MAX_ANALYSED_FRAMES {
            let error = ExportError::Stabilise("the source is too long to analyse".to_owned());
            return stop(&mut child, error);
        }
        if frames.is_multiple_of(15)
            && let Some(expected) = expected.filter(|expected| *expected > 0.0)
        {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            progress(((frames as f64 / expected).min(1.0)) as f32);
        }
    }
    let status = child
        .wait()
        .map_err(|error| ExportError::Stabilise(error.to_string()))?;
    if frames == 0 || !status.success() {
        return Err(ExportError::Stabilise(
            "FFmpeg could not decode the source".to_owned(),
        ));
    }
    Ok(motions)
}

/// A cached analysis: a header line (width, height, frame duration) and
/// the path as little-endian `f32` triples.
fn write_cached(file: &Path, analysis: &StabilisationAnalysis) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut bytes = format!(
        "prism-stabilise 1 {} {} {} {}\n",
        analysis.width,
        analysis.height,
        analysis.frame_duration.value(),
        analysis.frame_duration.timescale()
    )
    .into_bytes();
    bytes.extend(
        analysis
            .path
            .iter()
            .flatten()
            .flat_map(|value| value.to_le_bytes()),
    );
    let partial = file.with_extension("partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(partial, file)
}

/// The cached analysis in `file`, if it is whole and valid.
fn read_cached(file: &Path, source_fingerprint: &str) -> Option<StabilisationAnalysis> {
    let bytes = std::fs::read(file).ok()?;
    let end = bytes.iter().position(|byte| *byte == b'\n')?;
    let header = std::str::from_utf8(&bytes[..end]).ok()?;
    let fields: Vec<&str> = header.split(' ').collect();
    let [magic, "1", width, height, value, timescale] = fields.as_slice() else {
        return None;
    };
    if *magic != "prism-stabilise" {
        return None;
    }
    let body = &bytes[end + 1..];
    if !body.len().is_multiple_of(12) {
        return None;
    }
    let path = body
        .chunks_exact(12)
        .map(|frame| {
            let value = |at: usize| {
                f32::from_le_bytes([frame[at], frame[at + 1], frame[at + 2], frame[at + 3]])
            };
            [value(0), value(4), value(8)]
        })
        .collect();
    let analysis = StabilisationAnalysis {
        source_fingerprint: source_fingerprint.to_owned(),
        width: width.parse().ok()?,
        height: height.parse().ok()?,
        frame_duration: RationalTime::new(value.parse().ok()?, timescale.parse().ok()?).ok()?,
        path,
    };
    analysis.is_valid().then_some(analysis)
}

/// `project` with an analysis of every source a clip stabilises and that
/// has none, as export needs them; `None` when none was missing.
///
/// # Errors
///
/// Returns what [`analyse_stabilisation`] returns for a source.
pub(crate) fn with_missing_analyses(
    tools: (&Path, &Path),
    project: &prism_project::Project,
    cancellation: Option<&ExportCancellation>,
) -> Result<Option<prism_project::Project>, ExportError> {
    let missing: std::collections::BTreeSet<_> = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .filter(|clip| project.clip_stabilise(clip.id).is_some())
        .map(|clip| clip.media_id)
        .filter(|media| project.stabilisation_analysis(*media).is_none())
        .filter(|media| {
            project
                .media
                .get(media)
                .is_some_and(|asset| !asset.is_nested_sequence())
        })
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }
    let mut analysed = project.clone();
    for media in missing {
        let Some(asset) = project.media.get(&media) else {
            continue;
        };
        let analysis = analyse_stabilisation(
            tools,
            Path::new(&asset.source_path),
            None,
            cancellation,
            |_| {},
        )?;
        analysed.set_stabilisation_analysis(media, Some(analysis));
    }
    Ok(Some(analysed))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cached_analysis_reads_back_and_a_torn_one_is_ignored()
    -> Result<(), Box<dyn std::error::Error>> {
        let file =
            std::env::temp_dir().join(format!("prism-stab-cache-{}.stabilise", std::process::id()));
        let analysis = prism_project::StabilisationAnalysis {
            source_fingerprint: "ff:9".to_owned(),
            width: 320,
            height: 180,
            frame_duration: prism_timeline::RationalTime::new(1001, 24_000)?,
            path: vec![[0.0; 3], [1.25, -0.5, 0.002]],
        };
        super::write_cached(&file, &analysis)?;
        assert_eq!(super::read_cached(&file, "ff:9"), Some(analysis));
        let mut torn = std::fs::read(&file)?;
        torn.pop();
        std::fs::write(&file, torn)?;
        assert_eq!(super::read_cached(&file, "ff:9"), None);
        std::fs::remove_file(&file)?;
        Ok(())
    }

    #[test]
    fn the_analysed_picture_keeps_the_source_shape() {
        assert_eq!(super::analysed_size(1920, 1080), (320, 180));
        assert_eq!(super::analysed_size(1080, 1920), (180, 320));
        assert_eq!(super::analysed_size(3840, 1000), (320, 82));
        assert_eq!(super::analysed_size(8000, 100), (320, 48));
    }
}

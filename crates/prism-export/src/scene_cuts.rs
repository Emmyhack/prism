//! Scene-cut detection (#568; `docs/QUESTIONS.md`, "Scene-cut detection"):
//! where the picture of a source range changes from one shot to the next,
//! found by `FFmpeg`'s `scdet` filter (LGPL) on a small copy of the picture.

use super::{ExportCancellation, ExportError};
use prism_timeline::RationalTime;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// How readily a change of picture counts as a cut.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SceneSensitivity {
    /// Only clear changes of shot.
    Low,
    /// `scdet`'s own default.
    #[default]
    Medium,
    /// Also gentler changes, such as between similar shots.
    High,
}

impl SceneSensitivity {
    /// Every sensitivity, least first.
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// The `scdet` threshold: the scene score, 0 to 100, from which a frame
    /// starts a new shot.
    #[must_use]
    pub const fn threshold(self) -> u32 {
        match self {
            Self::Low => 15,
            Self::Medium => 10,
            Self::High => 6,
        }
    }

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// The sensitivity named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|sensitivity| sensitivity.name() == name)
    }
}

/// The width the picture is scaled to before it is compared: the scores
/// barely change, and it runs about 25 times faster than real time.
const ANALYSED_WIDTH: u32 = 320;

/// The source times, after `start`, at which a new shot begins within the
/// `duration` of `source` from `start`, in order, to the microsecond.
/// `progress` hears the fraction done now and then.
///
/// # Errors
///
/// Returns [`ExportError::InvalidSource`] for a missing file,
/// [`ExportError::Cancelled`] when cancelled, and
/// [`ExportError::SceneCuts`] when `FFmpeg` cannot run or fails.
pub fn detect_scene_cuts(
    ffmpeg: &Path,
    source: &Path,
    (start, duration): (RationalTime, RationalTime),
    sensitivity: SceneSensitivity,
    cancellation: Option<&ExportCancellation>,
    mut progress: impl FnMut(f32),
) -> Result<Vec<RationalTime>, ExportError> {
    if !source.is_file() {
        return Err(ExportError::InvalidSource(source.to_path_buf()));
    }
    let idle = AtomicBool::new(false);
    let cancelled = cancellation.map_or(&idle, ExportCancellation::flag);
    // Files, not pipes: a decoder started meanwhile on another thread (as
    // playback does) could inherit a pipe and keep it open (#556).
    let (report, log) = super::gpu_grades::scratch_files("scene-cuts");
    let result = run(
        ffmpeg,
        source,
        (start, duration),
        sensitivity,
        (&report, &log),
        cancelled,
        &mut progress,
    );
    let _ = std::fs::remove_file(&report);
    let _ = std::fs::remove_file(&log);
    let cuts = result?;
    progress(1.0);
    Ok(cuts)
}

fn run(
    ffmpeg: &Path,
    source: &Path,
    (start, duration): (RationalTime, RationalTime),
    sensitivity: SceneSensitivity,
    (report, log): (&Path, &Path),
    cancelled: &AtomicBool,
    progress: &mut impl FnMut(f32),
) -> Result<Vec<RationalTime>, ExportError> {
    let failed = |error: std::io::Error| ExportError::SceneCuts(error.to_string());
    std::fs::write(report, b"").map_err(failed)?;
    let mut child = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-ss"])
        .arg(super::format_timestamp(start)?)
        .arg("-t")
        .arg(super::format_timestamp(duration)?)
        .arg("-i")
        .arg(source)
        .args(["-an", "-sn", "-dn", "-vf"])
        .arg(format!(
            "scale={ANALYSED_WIDTH}:-2:flags=area,scdet=threshold={},metadata=print:file={}",
            sensitivity.threshold(),
            prism_render::filter_path(&report.to_string_lossy())
        ))
        .args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(log).map_err(failed)?)
        .spawn()
        .map_err(|error| ExportError::SceneCuts(format!("could not start FFmpeg: {error}")))?;
    let mut reader = BufReader::new(std::fs::File::open(report).map_err(failed)?);
    let mut reading = Reading {
        length: duration.as_seconds_f64().max(f64::EPSILON),
        start,
        line: String::new(),
        shown: 0.0,
        cuts: Vec::new(),
    };
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ExportError::Cancelled);
        }
        let exited = child.try_wait().map_err(failed)?;
        // Everything written so far, line by line; a line still being
        // written waits for the next pass.
        reading.read(&mut reader, progress)?;
        match exited {
            Some(status) if status.success() => {
                reading.read(&mut reader, progress)?;
                return Ok(reading.cuts);
            }
            Some(_) => {
                let message = std::fs::read_to_string(log).unwrap_or_default();
                return Err(ExportError::SceneCuts(message.trim().to_owned()));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
}

/// What has been read of `scdet`'s report.
struct Reading {
    length: f64,
    start: RationalTime,
    line: String,
    shown: f64,
    cuts: Vec<RationalTime>,
}

impl Reading {
    fn read(
        &mut self,
        reader: &mut BufReader<std::fs::File>,
        progress: &mut impl FnMut(f32),
    ) -> Result<(), ExportError> {
        loop {
            let read = reader
                .read_line(&mut self.line)
                .map_err(|error| ExportError::SceneCuts(error.to_string()))?;
            if read == 0 || !self.line.ends_with('\n') {
                return Ok(());
            }
            let line = std::mem::take(&mut self.line);
            self.take(line.trim_end(), progress)?;
        }
    }

    fn take(&mut self, line: &str, progress: &mut impl FnMut(f32)) -> Result<(), ExportError> {
        // `frame:12 pts:6144 pts_time:0.4` starts each frame's entry.
        if let Some(time) = line
            .split_whitespace()
            .find_map(|field| field.strip_prefix("pts_time:"))
            .and_then(|time| time.parse::<f64>().ok())
        {
            let done = (time / self.length).clamp(0.0, 1.0);
            if done - self.shown >= 0.01 {
                self.shown = done;
                #[allow(clippy::cast_possible_truncation)]
                progress(done as f32);
            }
        }
        if let Some(time) = line
            .strip_prefix("lavfi.scd.time=")
            .and_then(|time| time.parse::<f64>().ok())
            .filter(|time| *time > 0.0)
        {
            #[allow(clippy::cast_possible_truncation)]
            let micros = (time * 1_000_000.0).round() as i64;
            let offset = RationalTime::new(micros, 1_000_000)
                .map_err(|error| ExportError::SceneCuts(error.to_string()))?;
            self.cuts.push(self.start.checked_add(offset)?);
        }
        Ok(())
    }
}

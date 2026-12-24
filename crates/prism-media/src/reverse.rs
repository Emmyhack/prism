//! Reversed renders for Reverse (`docs/QUESTIONS.md`, "Reverse clips").
//!
//! `FFmpeg`'s `reverse` filter keeps every decoded frame in memory, so the
//! source is reversed one chunk at a time, last chunk first, and the chunks
//! are joined without re-encoding. Picture is near-lossless H.264 and sound
//! is 16-bit PCM in a MOV file, so chunk joins add no gaps. Like proxies, the
//! render is cancellable, written beside the destination first, and never
//! replaces an existing file.

use super::{AtomicBool, Command, MediaError, Ordering, Path, PathBuf, Stdio, fs};
use prism_timeline::RationalTime;
use std::fmt::Write;

/// Seconds of source reversed at a time: bounds memory to one chunk's frames.
const CHUNK_SECONDS: i64 = 1;

/// A request to render `source` reversed into `output`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReverseRequest {
    /// Original media.
    pub source: PathBuf,
    /// No-clobber destination (a `.mov` file).
    pub output: PathBuf,
    /// Exact source duration to reverse, from its start.
    pub duration: RationalTime,
    /// Whether the source has picture.
    pub video: bool,
    /// Whether the source has sound.
    pub audio: bool,
}

/// Renders reversed media with an explicitly configured `FFmpeg`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FfmpegReverseRenderer {
    executable: PathBuf,
}

fn failed(stderr: impl Into<String>) -> MediaError {
    MediaError::ReverseRender {
        stderr: stderr.into(),
    }
}

impl FfmpegReverseRenderer {
    /// Creates a renderer using an explicitly configured `FFmpeg` executable.
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Renders the request, calling `progress` with the finished fraction
    /// (0 to 1) after each chunk.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError`] for an invalid request, an existing destination,
    /// cancellation, or an `FFmpeg` failure; partial output is removed.
    pub fn render(
        &self,
        request: &ReverseRequest,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(f32),
    ) -> Result<PathBuf, MediaError> {
        if !request.source.is_file() {
            return Err(failed(format!(
                "{} is not a file",
                request.source.display()
            )));
        }
        if request.output.exists() {
            return Err(MediaError::ProxyDestinationExists(request.output.clone()));
        }
        if !request.duration.is_positive() || !(request.video || request.audio) {
            return Err(failed("nothing to reverse"));
        }
        let parent = request
            .output
            .parent()
            .filter(|parent| parent.is_dir())
            .ok_or_else(|| MediaError::InvalidProxyOutputParent(request.output.clone()))?;
        let work = parent.join(format!(
            ".{}.reverse-{}",
            request
                .output
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("reversed"),
            std::process::id()
        ));
        fs::create_dir_all(&work)?;
        let result = self.render_in(request, &work, cancelled, &mut progress);
        let _ = fs::remove_dir_all(&work);
        result
    }

    fn render_in(
        &self,
        request: &ReverseRequest,
        work: &Path,
        cancelled: &AtomicBool,
        progress: &mut impl FnMut(f32),
    ) -> Result<PathBuf, MediaError> {
        // Whole chunks, then one partial chunk at the end if any remains.
        let chunk = RationalTime::from_integer(CHUNK_SECONDS);
        let mut starts = Vec::new();
        let mut start = RationalTime::ZERO;
        while start < request.duration {
            starts.push(start);
            start = start.checked_add(chunk)?;
        }
        let mut list = String::new();
        for (index, start) in starts.iter().rev().enumerate() {
            if cancelled.load(Ordering::Acquire) {
                return Err(MediaError::ProxyCancelled);
            }
            let length = request.duration.checked_sub(*start)?.min(chunk);
            let piece = work.join(format!("chunk-{index:06}.mov"));
            let mut command = Command::new(&self.executable);
            command
                .args(["-v", "error", "-y", "-ss"])
                .arg(seconds(*start))
                .arg("-t")
                .arg(seconds(length))
                .arg("-i")
                .arg(&request.source);
            if request.video {
                command.args([
                    "-map", "0:v:0", "-vf", "reverse", "-c:v", "libx264", "-crf", "12", "-preset",
                    "veryfast", "-pix_fmt", "yuv420p", "-g", "15",
                ]);
            } else {
                command.arg("-vn");
            }
            if request.audio {
                command.args([
                    "-map",
                    "0:a:0",
                    "-af",
                    "areverse",
                    "-c:a",
                    "pcm_s16le",
                    "-ar",
                    "48000",
                ]);
            } else {
                command.arg("-an");
            }
            run(command.arg(&piece), cancelled)?;
            let _ = writeln!(list, "file '{}'", piece.display());
            // Joining the chunks counts as one more step.
            #[allow(clippy::cast_precision_loss)]
            progress((index + 1) as f32 / (starts.len() + 1) as f32);
        }
        let list_path = work.join("chunks.txt");
        fs::write(&list_path, list)?;
        let joined = work.join("joined.mov");
        let mut command = Command::new(&self.executable);
        command
            .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
            .arg(&list_path)
            .args(["-c", "copy"])
            .arg(&joined);
        run(&mut command, cancelled)?;
        fs::hard_link(&joined, &request.output).map_err(|error| {
            if request.output.exists() {
                MediaError::ProxyDestinationExists(request.output.clone())
            } else {
                failed(error.to_string())
            }
        })?;
        progress(1.0);
        Ok(request.output.clone())
    }
}

fn seconds(time: RationalTime) -> String {
    format!("{:.6}", time.as_seconds_f64())
}

/// Runs one `FFmpeg` step, killing it if `cancelled` is set.
pub(super) fn run(command: &mut Command, cancelled: &AtomicBool) -> Result<(), MediaError> {
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| failed(error.to_string()))?;
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(MediaError::ProxyCancelled);
        }
        if child
            .try_wait()
            .map_err(|error| failed(error.to_string()))?
            .is_some()
        {
            let output = child
                .wait_with_output()
                .map_err(|error| failed(error.to_string()))?;
            if !output.status.success() {
                return Err(failed(String::from_utf8_lossy(&output.stderr).into_owned()));
            }
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

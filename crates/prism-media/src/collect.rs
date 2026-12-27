//! Project Manager's media work (`docs/QUESTIONS.md`, "Project Manager"):
//! a copy of a file checked against the original by SHA-256, and a copy of
//! the part of a file a project uses, re-encoded to an editing codec so it
//! starts exactly where asked.

use crate::MediaError;
use crate::camera_card::{hash_file, hex};
use prism_timeline::RationalTime;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Bytes read and written at a time while copying.
const COPY_BLOCK: usize = 1 << 20;

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Copies `source` to `destination` (which must not exist) through a hidden
/// file beside it, reads the copy back and compares it with the original by
/// SHA-256 before giving it its name, keeps the original's modified time,
/// and returns the SHA-256. `progress` is told the bytes copied so far.
///
/// # Errors
///
/// Returns [`MediaError::ProxyDestinationExists`] when `destination` exists,
/// [`MediaError::OperationCancelled`] when `cancelled` is set, an I/O error,
/// or [`MediaError::Trim`] when the copy does not match (it is removed).
pub fn copy_file_verified(
    source: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<String, MediaError> {
    if destination.exists() {
        return Err(MediaError::ProxyDestinationExists(
            destination.to_path_buf(),
        ));
    }
    let parent = destination
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| MediaError::InvalidProxyOutputParent(destination.to_path_buf()))?;
    let work = parent.join(format!(
        ".{}.copy-{}",
        file_name(destination),
        std::process::id()
    ));
    let result = (|| {
        let mut input = fs::File::open(source)?;
        let mut output = fs::File::create(&work)?;
        let mut hasher = Sha256::new();
        let mut block = vec![0; COPY_BLOCK];
        let mut copied = 0_u64;
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(MediaError::OperationCancelled);
            }
            let read = input.read(&mut block)?;
            if read == 0 {
                break;
            }
            hasher.update(&block[..read]);
            output.write_all(&block[..read])?;
            copied += read as u64;
            progress(copied);
        }
        output.sync_all()?;
        if let Ok(modified) = source.metadata().and_then(|metadata| metadata.modified()) {
            let _ = output.set_modified(modified);
        }
        drop(output);
        let expected = hex(&hasher.finalize());
        if hash_file(&work, cancelled)? != expected {
            return Err(MediaError::Trim {
                reason: format!(
                    "the copy of {} does not match the original",
                    file_name(source)
                ),
            });
        }
        fs::hard_link(&work, destination)?;
        Ok(expected)
    })();
    let _ = fs::remove_file(&work);
    result
}

/// The part of a media file to keep, and where.
#[derive(Clone, Debug)]
pub struct TrimRequest {
    /// The original file.
    pub source: PathBuf,
    /// Where the kept part starts in the original.
    pub start: RationalTime,
    /// How long it lasts.
    pub duration: RationalTime,
    /// The new file: a `QuickTime` movie (`ProRes` 422 HQ picture, 24-bit
    /// sound) when `video`, else a WAV or `QuickTime` file of 24-bit sound.
    pub output: PathBuf,
    /// Whether the original has a picture.
    pub video: bool,
}

fn seconds(time: RationalTime) -> String {
    format!("{:.6}", time.as_seconds_f64())
}

/// Writes the kept part of a file, re-encoded so its first frame is the
/// first frame at or after `start`, with the original's tags.
///
/// # Errors
///
/// Returns [`MediaError`] for an existing destination, a missing folder,
/// cancellation, or an `FFmpeg` failure; partial output is removed.
pub fn trim_media(
    ffmpeg: &Path,
    request: &TrimRequest,
    cancelled: &AtomicBool,
) -> Result<PathBuf, MediaError> {
    let output = &request.output;
    if output.exists() {
        return Err(MediaError::ProxyDestinationExists(output.clone()));
    }
    if request.start.is_negative() || !request.duration.is_positive() {
        return Err(MediaError::Trim {
            reason: "the range to keep is empty".to_owned(),
        });
    }
    let parent = output
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| MediaError::InvalidProxyOutputParent(output.clone()))?;
    let extension = output
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let work = parent.join(format!(
        ".{}.trim-{}.{extension}",
        file_name(output),
        std::process::id()
    ));
    let mut command = Command::new(ffmpeg);
    command
        .args(["-v", "error", "-y", "-ss", &seconds(request.start), "-i"])
        .arg(&request.source)
        .args(["-t", &seconds(request.duration), "-map_metadata", "0"]);
    if request.video {
        command.args([
            "-map",
            "0:v:0",
            "-map",
            "0:a?",
            "-c:v",
            "prores_ks",
            "-profile:v",
            "3",
            "-pix_fmt",
            "yuv422p10le",
        ]);
    } else {
        command.args(["-map", "0:a"]);
    }
    command.args(["-c:a", "pcm_s24le"]).arg(&work);
    let result = super::reverse::run(&mut command, cancelled)
        .map_err(|error| match error {
            MediaError::ReverseRender { stderr } => MediaError::Trim {
                reason: format!("{}: {}", file_name(&request.source), stderr.trim()),
            },
            other => other,
        })
        .and_then(|()| {
            fs::hard_link(&work, output).map_err(|error| MediaError::Trim {
                reason: error.to_string(),
            })
        });
    let _ = fs::remove_file(&work);
    result.map(|()| output.clone())
}

#[cfg(test)]
mod tests {
    use super::copy_file_verified;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_checked_copy_matches_and_never_replaces() -> Result<(), Box<dyn std::error::Error>> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("prism-collect-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let source = folder.join("a.mov");
        std::fs::write(&source, vec![3_u8; 2_500_000])?;
        let copy = folder.join("b.mov");
        let never = AtomicBool::new(false);
        let mut seen = 0;
        let hash = copy_file_verified(&source, &copy, &never, &mut |bytes| seen = bytes)?;
        assert_eq!(seen, 2_500_000);
        assert_eq!(hash.len(), 64);
        assert_eq!(std::fs::read(&copy)?, std::fs::read(&source)?);
        assert!(copy_file_verified(&source, &copy, &never, &mut |_| {}).is_err());
        let names: Vec<_> = std::fs::read_dir(&folder)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(names.len(), 2, "no work file is left: {names:?}");
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}

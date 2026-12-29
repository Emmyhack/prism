//! Project Manager's media work (`docs/QUESTIONS.md`, "Project Manager"):
//! a copy of a file checked against the original by SHA-256, and a copy of
//! the part of a file a project uses, re-encoded to a chosen codec so it
//! starts exactly where asked, keeping the original's timecode
//! (`docs/QUESTIONS.md`, "Project Manager: timecode and codecs (#723)").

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

/// The codec a trimmed copy's picture is written in, always in a
/// `QuickTime` movie with 24-bit sound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TrimCodec {
    /// Apple `ProRes` 422 HQ, 10-bit: the safe editing default.
    #[default]
    ProRes422Hq,
    /// Apple `ProRes` 422, 10-bit.
    ProRes422,
    /// Apple `ProRes` 422 LT, 10-bit and smaller.
    ProRes422Lt,
    /// Avid `DNxHR` HQ, 8-bit, for Avid and broadcast pipelines.
    DnxhrHq,
    /// H.264 at high quality, much smaller but slower to edit.
    H264,
}

impl TrimCodec {
    /// Every codec, in menu order.
    pub const ALL: [Self; 5] = [
        Self::ProRes422Hq,
        Self::ProRes422,
        Self::ProRes422Lt,
        Self::DnxhrHq,
        Self::H264,
    ];

    /// The name shown in menus and reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ProRes422Hq => "ProRes 422 HQ",
            Self::ProRes422 => "ProRes 422",
            Self::ProRes422Lt => "ProRes 422 LT",
            Self::DnxhrHq => "DNxHR HQ",
            Self::H264 => "H.264",
        }
    }

    /// The `FFmpeg` arguments that encode the picture.
    fn video_args(self) -> &'static [&'static str] {
        match self {
            Self::ProRes422Hq => &[
                "-c:v",
                "prores_ks",
                "-profile:v",
                "3",
                "-pix_fmt",
                "yuv422p10le",
            ],
            Self::ProRes422 => &[
                "-c:v",
                "prores_ks",
                "-profile:v",
                "2",
                "-pix_fmt",
                "yuv422p10le",
            ],
            Self::ProRes422Lt => &[
                "-c:v",
                "prores_ks",
                "-profile:v",
                "1",
                "-pix_fmt",
                "yuv422p10le",
            ],
            Self::DnxhrHq => &[
                "-c:v",
                "dnxhd",
                "-profile:v",
                "dnxhr_hq",
                "-pix_fmt",
                "yuv422p",
            ],
            Self::H264 => &[
                "-c:v", "libx264", "-preset", "medium", "-crf", "16", "-pix_fmt", "yuv420p",
            ],
        }
    }
}

/// The timecode `offset` later than `timecode`, at `rate` frames a second
/// and in the same numbering (drop-frame or not): where a copy trimmed
/// `offset` into a file starts. `None` when `timecode` cannot be read.
#[must_use]
pub fn shifted_timecode(
    timecode: &str,
    rate: RationalTime,
    offset: RationalTime,
) -> Option<String> {
    let text = timecode.trim();
    let drop = text.contains(';') || text.contains('.');
    let numbering = prism_timeline::Timecode::new(rate, drop)?;
    if drop != numbering.is_drop_frame() || text.split([':', ';', '.']).count() != 4 {
        return None;
    }
    let start = numbering.parse(text).filter(|frame| *frame >= 0)?;
    let frame = start.checked_add(numbering.frame_at(offset))?;
    Some(numbering.format(frame))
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
    /// The new file: a `QuickTime` movie (picture in [`Self::codec`],
    /// 24-bit sound) when `video`, else a WAV or `QuickTime` file of 24-bit
    /// sound.
    pub output: PathBuf,
    /// Whether the original has a picture.
    pub video: bool,
    /// The picture's codec.
    pub codec: TrimCodec,
    /// The timecode the copy's first frame is given, usually from
    /// [`shifted_timecode`]; none leaves the copy without one.
    pub timecode: Option<String>,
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
        command
            .args(["-map", "0:v:0", "-map", "0:a?"])
            .args(request.codec.video_args());
        // The original's timecode would name the wrong frame: the copy's
        // is moved on by what was trimmed off, or left out.
        command.args(["-metadata", "timecode=", "-metadata:s:v:0", "timecode="]);
        if let Some(timecode) = &request.timecode {
            command.args(["-write_tmcd", "1", "-timecode", timecode]);
        }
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
    use super::{TrimCodec, copy_file_verified, shifted_timecode};
    use prism_timeline::RationalTime;

    #[test]
    fn trimmed_copies_start_their_timecode_where_they_were_cut()
    -> Result<(), Box<dyn std::error::Error>> {
        let rate = RationalTime::from_integer(25);
        let two_seconds = RationalTime::from_integer(2);
        assert_eq!(
            shifted_timecode("10:00:00:00", rate, two_seconds).as_deref(),
            Some("10:00:02:00")
        );
        assert_eq!(
            shifted_timecode("01:59:59:24", rate, RationalTime::new(1, 25)?).as_deref(),
            Some("02:00:00:00")
        );
        // Drop-frame stays drop-frame: a minute on from 00:00:59;29 skips
        // 01:00:00 and 01:00:01.
        let ntsc = RationalTime::new(30_000, 1_001)?;
        assert_eq!(
            shifted_timecode("00:00:59;29", ntsc, RationalTime::new(1_001, 30_000)?).as_deref(),
            Some("00:01:00;02")
        );
        assert_eq!(shifted_timecode("not a timecode", rate, two_seconds), None);
        assert_eq!(TrimCodec::default(), TrimCodec::ProRes422Hq);
        for codec in TrimCodec::ALL {
            assert!(codec.video_args().contains(&"-c:v"), "{}", codec.label());
        }
        Ok(())
    }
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

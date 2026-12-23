//! The encoders an `FFmpeg` executable offers, read once per executable.

use super::{MediaError, MediaProcessControl, Path, PathBuf, supervised_process};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

static LISTINGS: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

/// The `ffmpeg -encoders` listing for `ffmpeg`, read once per executable.
///
/// # Errors
///
/// Returns an error if `ffmpeg` cannot be run or does not finish.
pub fn ffmpeg_encoder_listing(ffmpeg: &Path) -> Result<String, MediaError> {
    if let Some(listing) = LISTINGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(ffmpeg)
    {
        return Ok(listing.clone());
    }
    let mut command = Command::new(ffmpeg);
    command.args(["-hide_banner", "-encoders"]);
    let output = supervised_process::capture(
        &mut command,
        4 * 1024 * 1024,
        65_536,
        MediaProcessControl {
            timeout: Duration::from_secs(30),
            cancelled: &AtomicBool::new(false),
        },
    )?;
    let listing = String::from_utf8_lossy(&output.stdout).into_owned();
    LISTINGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(ffmpeg.to_path_buf(), listing.clone());
    Ok(listing)
}

/// Whether an `ffmpeg -encoders` listing offers the encoder `name` of
/// `kind` (`'V'` video, `'A'` audio, `'S'` subtitle).
#[must_use]
pub fn lists_encoder(listing: &str, kind: char, name: &str) -> bool {
    listing.lines().any(|line| {
        let mut fields = line.split_whitespace();
        // Lines look like " V....D libx264  libx264 H.264 / AVC ...".
        fields.next().is_some_and(|flags| flags.starts_with(kind)) && fields.next() == Some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::lists_encoder;

    #[test]
    fn finds_encoders_by_kind_and_exact_name() {
        let listing = " V....D libx265   libx265 H.265 / HEVC\n A....D libmp3lame  MP3\n";
        assert!(lists_encoder(listing, 'V', "libx265"));
        assert!(lists_encoder(listing, 'A', "libmp3lame"));
        assert!(!lists_encoder(listing, 'A', "libx265"));
        assert!(!lists_encoder(listing, 'V', "libx26"));
    }
}

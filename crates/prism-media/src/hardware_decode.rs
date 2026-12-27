//! Hardware-accelerated decoding (`docs/QUESTIONS.md`, "Hardware
//! decoding"): when chosen, the processes that decode pictures for
//! playback, paused frames and export ask `FFmpeg` for the platform's
//! decoder (`-hwaccel videotoolbox` on macOS, `d3d11va` or `dxva2` on
//! Windows, `vaapi` or `cuda` on Linux), if the configured `FFmpeg` lists
//! it. Decoded frames come back to system memory, so every filter works as
//! before, and `FFmpeg` itself decodes in software a codec the hardware
//! cannot. A file whose hardware decode fails anyway is remembered and
//! decoded in software from then on.

use super::{MediaProcessControl, supervised_process};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Whether to decode pictures on the GPU's video decoder.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HardwareDecode {
    /// Decode in software (the default).
    #[default]
    Off,
    /// Use the platform's hardware decoder when `FFmpeg` offers it.
    Auto,
}

impl HardwareDecode {
    /// Reads `off` or `auto` (as `PRISM_HWACCEL` takes them), ignoring case
    /// and surrounding space.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

/// The environment variable that overrides the chosen setting.
pub const HARDWARE_DECODE_VARIABLE: &str = "PRISM_HWACCEL";

/// The method in use, if any.
static METHOD: Mutex<Option<&'static str>> = Mutex::new(None);
/// Files whose hardware decode failed, decoded in software from then on.
static SOFTWARE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The methods an `ffmpeg -hwaccels` listing offers, in its order.
#[must_use]
pub fn parse_hwaccels(listing: &str) -> Vec<&str> {
    listing
        .lines()
        .skip_while(|line| !line.trim_end().ends_with(':'))
        .skip(1)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The platform's methods, preferred first, for `os` as
/// [`std::env::consts::OS`] names it.
#[must_use]
pub const fn platform_methods(os: &str) -> &'static [&'static str] {
    match os.as_bytes() {
        b"macos" => &["videotoolbox"],
        b"windows" => &["d3d11va", "dxva2"],
        b"linux" => &["vaapi", "cuda"],
        _ => &[],
    }
}

/// The first of `os`'s methods that `listing` offers.
#[must_use]
pub fn choose_method(listing: &str, os: &str) -> Option<&'static str> {
    let offered = parse_hwaccels(listing);
    platform_methods(os)
        .iter()
        .copied()
        .find(|method| offered.contains(method))
}

/// The setting to apply: `PRISM_HWACCEL`'s value when it is `off` or
/// `auto`, otherwise `chosen`.
#[must_use]
pub fn effective_choice(chosen: HardwareDecode, variable: Option<&str>) -> HardwareDecode {
    variable.and_then(HardwareDecode::parse).unwrap_or(chosen)
}

/// Applies `chosen` (or `PRISM_HWACCEL` over it) for every later decode
/// and returns the method now in use. `Auto` runs `ffmpeg -hwaccels` once;
/// when `FFmpeg` cannot be run or offers none of the platform's methods,
/// decoding stays in software.
pub fn configure_hardware_decode(ffmpeg: &Path, chosen: HardwareDecode) -> Option<&'static str> {
    let variable = std::env::var(HARDWARE_DECODE_VARIABLE).ok();
    let method = match effective_choice(chosen, variable.as_deref()) {
        HardwareDecode::Off => None,
        HardwareDecode::Auto => hwaccel_listing(ffmpeg)
            .and_then(|listing| choose_method(&listing, std::env::consts::OS)),
    };
    *METHOD.lock().unwrap_or_else(PoisonError::into_inner) = method;
    method
}

fn hwaccel_listing(ffmpeg: &Path) -> Option<String> {
    let mut command = Command::new(ffmpeg);
    command.args(["-hide_banner", "-hwaccels"]);
    let output = supervised_process::capture(
        &mut command,
        65_536,
        65_536,
        MediaProcessControl {
            timeout: Duration::from_secs(10),
            cancelled: &AtomicBool::new(false),
        },
    )
    .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The method in use, if any.
#[must_use]
pub fn hardware_decode_method() -> Option<&'static str> {
    *METHOD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The input arguments that decode `path` in hardware (`-hwaccel` and the
/// method), placed before its `-i`; none when decoding is in software, for
/// a still image, or once the file has fallen back.
#[must_use]
pub fn hardware_decode_arguments(path: &Path) -> Vec<OsString> {
    hardware_arguments(hardware_decode_method(), path)
}

fn hardware_arguments(method: Option<&'static str>, path: &Path) -> Vec<OsString> {
    let Some(method) = method else {
        return Vec::new();
    };
    if super::is_still_image(path)
        || SOFTWARE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(path)
    {
        return Vec::new();
    }
    vec![OsString::from("-hwaccel"), OsString::from(method)]
}

/// Remembers that `path` failed to decode in hardware, so later decodes of
/// it are in software. Returns whether it was decoding in hardware, which
/// is when a retry in software can help.
pub fn decode_in_software(path: &Path) -> bool {
    let was_hardware = !hardware_decode_arguments(path).is_empty();
    if was_hardware {
        SOFTWARE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_path_buf());
    }
    was_hardware
}

#[cfg(test)]
mod tests {
    use super::{
        HardwareDecode, choose_method, effective_choice, hardware_arguments, parse_hwaccels,
    };
    use std::path::Path;

    const MAC: &str = "Hardware acceleration methods:\nvideotoolbox\n\n";
    const LINUX: &str = "Hardware acceleration methods:\nvdpau\ncuda\nvaapi\ndrm\nopencl\n";

    #[test]
    fn reads_the_listing_and_prefers_the_platform_method() {
        assert_eq!(parse_hwaccels(MAC), ["videotoolbox"]);
        assert_eq!(parse_hwaccels(LINUX).len(), 5);
        assert_eq!(parse_hwaccels("Hardware acceleration methods:\n"), [""; 0]);
        assert_eq!(choose_method(MAC, "macos"), Some("videotoolbox"));
        // VA-API before CUDA, whatever the listing's order.
        assert_eq!(choose_method(LINUX, "linux"), Some("vaapi"));
        let windows = "Hardware acceleration methods:\ndxva2\nqsv\nd3d11va\n";
        assert_eq!(choose_method(windows, "windows"), Some("d3d11va"));
        assert_eq!(choose_method(MAC, "linux"), None);
        assert_eq!(choose_method(LINUX, "freebsd"), None);
    }

    #[test]
    fn the_variable_overrides_the_choice() {
        assert_eq!(HardwareDecode::parse(" AUTO "), Some(HardwareDecode::Auto));
        assert_eq!(HardwareDecode::parse("on"), None);
        assert_eq!(
            effective_choice(HardwareDecode::Off, Some("auto")),
            HardwareDecode::Auto
        );
        assert_eq!(
            effective_choice(HardwareDecode::Auto, Some("off")),
            HardwareDecode::Off
        );
        // An unknown value leaves the choice alone.
        assert_eq!(
            effective_choice(HardwareDecode::Auto, Some("yes")),
            HardwareDecode::Auto
        );
        assert_eq!(
            effective_choice(HardwareDecode::Off, None),
            HardwareDecode::Off
        );
    }

    #[test]
    fn arguments_skip_software_and_still_images() {
        let joined = |method, path: &str| {
            hardware_arguments(method, Path::new(path))
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            joined(Some("videotoolbox"), "/media/take.mov"),
            "-hwaccel videotoolbox"
        );
        assert_eq!(joined(None, "/media/take.mov"), "");
        assert_eq!(joined(Some("videotoolbox"), "/media/logo.png"), "");
    }
}

//! H.264 encoder selection (ADR-012 decision 1).
//!
//! Prism's exports and proxies are H.264. `libx264` is GPL, so Prism must
//! also work with an `FFmpeg` built without GPL components. The encoder is
//! chosen at run time from what the configured `FFmpeg` reports, in
//! [`H264Encoder::PREFERENCE`] order: `libx264` first, so existing builds and
//! quality gates are unchanged, then the platform encoders and `OpenH264`. Set
//! `PRISM_H264_ENCODER` to an encoder name to force one.

use super::{MediaError, MediaProcessControl, Path, PathBuf, supervised_process};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// An H.264 encoder Prism knows how to drive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum H264Encoder {
    /// `libx264` (GPL-2.0-or-later; needs a GPL `FFmpeg` build).
    X264,
    /// Apple `VideoToolbox` (`h264_videotoolbox`, macOS).
    VideoToolbox,
    /// Windows Media Foundation (`h264_mf`).
    MediaFoundation,
    /// Cisco `OpenH264` (`libopenh264`, BSD-2-Clause).
    OpenH264,
}

impl H264Encoder {
    /// Selection order when several are available.
    pub const PREFERENCE: [Self; 4] = [
        Self::X264,
        Self::VideoToolbox,
        Self::MediaFoundation,
        Self::OpenH264,
    ];

    /// The `FFmpeg` encoder name.
    #[must_use]
    pub const fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::X264 => "libx264",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::MediaFoundation => "h264_mf",
            Self::OpenH264 => "libopenh264",
        }
    }

    /// Whether using this encoder requires a GPL `FFmpeg` build.
    #[must_use]
    pub const fn requires_gpl(self) -> bool {
        matches!(self, Self::X264)
    }

    /// The encoder with this `FFmpeg` name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::PREFERENCE
            .into_iter()
            .find(|encoder| encoder.ffmpeg_name() == name.trim())
    }

    fn base(self) -> Vec<String> {
        let mut arguments = vec!["-c:v".to_owned(), self.ffmpeg_name().to_owned()];
        match self {
            Self::X264 => arguments.extend(["-profile:v".into(), "high".into()]),
            // Allow the software path where no hardware encoder exists.
            Self::VideoToolbox => arguments.extend([
                "-profile:v".into(),
                "high".into(),
                "-allow_sw".into(),
                "1".into(),
            ]),
            Self::MediaFoundation | Self::OpenH264 => {}
        }
        let pixel_format = if self == Self::MediaFoundation {
            "nv12"
        } else {
            "yuv420p"
        };
        arguments.extend(["-pix_fmt".into(), pixel_format.into()]);
        arguments
    }

    /// Arguments encoding at an average `kbps`.
    #[must_use]
    pub fn bitrate_arguments(self, kbps: u32) -> Vec<String> {
        let mut arguments = self.base();
        arguments.extend(["-b:v".into(), format!("{kbps}k")]);
        arguments
    }

    /// Arguments for near-transparent quality: CRF 18 with `libx264`, or a
    /// high average bitrate for encoders without a constant-quality mode.
    #[must_use]
    pub fn high_quality_arguments(self) -> Vec<String> {
        if self == Self::X264 {
            let mut arguments = self.base();
            arguments.extend(["-crf".into(), "18".into()]);
            arguments
        } else {
            self.bitrate_arguments(20_000)
        }
    }
}

/// Picks an encoder from `ffmpeg -encoders` output, or `forced` by name.
#[must_use]
pub fn select_h264_encoder(encoder_listing: &str, forced: Option<&str>) -> Option<H264Encoder> {
    let available = |encoder: H264Encoder| {
        encoder_listing.lines().any(|line| {
            let mut fields = line.split_whitespace();
            // Lines look like " V....D libx264  libx264 H.264 / AVC ...".
            fields.next().is_some_and(|flags| flags.starts_with('V'))
                && fields.next() == Some(encoder.ffmpeg_name())
        })
    };
    if let Some(name) = forced.filter(|name| !name.trim().is_empty()) {
        return H264Encoder::from_name(name).filter(|encoder| available(*encoder));
    }
    H264Encoder::PREFERENCE
        .into_iter()
        .find(|encoder| available(*encoder))
}

static DETECTED: Mutex<BTreeMap<PathBuf, H264Encoder>> = Mutex::new(BTreeMap::new());

/// The H.264 encoder to use with `ffmpeg`, detected once per executable
/// (honouring `PRISM_H264_ENCODER`).
///
/// # Errors
///
/// Returns [`MediaError::NoH264Encoder`] when `ffmpeg` offers none Prism can
/// drive (or not the forced one), or an error if inspection fails.
pub fn detect_h264_encoder(ffmpeg: &Path) -> Result<H264Encoder, MediaError> {
    let forced = std::env::var("PRISM_H264_ENCODER").ok();
    if forced.is_none()
        && let Some(encoder) = DETECTED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(ffmpeg)
    {
        return Ok(*encoder);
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
    let listing = String::from_utf8_lossy(&output.stdout);
    let encoder = select_h264_encoder(&listing, forced.as_deref()).ok_or_else(|| {
        MediaError::NoH264Encoder {
            wanted: forced.unwrap_or_else(|| {
                H264Encoder::PREFERENCE
                    .iter()
                    .map(|encoder| encoder.ffmpeg_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
        }
    })?;
    if std::env::var_os("PRISM_H264_ENCODER").is_none() {
        DETECTED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ffmpeg.to_path_buf(), encoder);
    }
    Ok(encoder)
}

#[cfg(test)]
mod tests {
    use super::{H264Encoder, select_h264_encoder};

    const LISTING: &str = "Encoders:\n V....D = Video\n ------\n V....D libx264              libx264 H.264 / AVC\n V....D h264_videotoolbox    VideoToolbox H.264 Encoder\n A....D aac                  AAC\n";

    #[test]
    fn prefers_x264_then_platform_encoders_and_honours_a_forced_choice() {
        assert_eq!(select_h264_encoder(LISTING, None), Some(H264Encoder::X264));
        let lgpl = LISTING.replace("libx264 ", "libother ");
        assert_eq!(
            select_h264_encoder(&lgpl, None),
            Some(H264Encoder::VideoToolbox)
        );
        assert_eq!(
            select_h264_encoder(LISTING, Some("h264_videotoolbox")),
            Some(H264Encoder::VideoToolbox)
        );
        assert_eq!(
            select_h264_encoder(LISTING, Some("h264_mf")),
            None,
            "forced but absent"
        );
        assert_eq!(select_h264_encoder(" A....D aac  AAC\n", None), None);
        assert_eq!(
            select_h264_encoder(LISTING, Some("")),
            Some(H264Encoder::X264)
        );
    }

    #[test]
    fn arguments_match_each_encoder() {
        assert_eq!(
            H264Encoder::X264.bitrate_arguments(8_000).join(" "),
            "-c:v libx264 -profile:v high -pix_fmt yuv420p -b:v 8000k"
        );
        assert_eq!(
            H264Encoder::VideoToolbox.bitrate_arguments(8_000).join(" "),
            "-c:v h264_videotoolbox -profile:v high -allow_sw 1 -pix_fmt yuv420p -b:v 8000k"
        );
        assert_eq!(
            H264Encoder::MediaFoundation
                .bitrate_arguments(500)
                .join(" "),
            "-c:v h264_mf -pix_fmt nv12 -b:v 500k"
        );
        assert!(
            H264Encoder::X264
                .high_quality_arguments()
                .join(" ")
                .ends_with("-crf 18")
        );
        assert!(
            H264Encoder::OpenH264
                .high_quality_arguments()
                .join(" ")
                .ends_with("-b:v 20000k")
        );
        assert!(H264Encoder::X264.requires_gpl() && !H264Encoder::OpenH264.requires_gpl());
    }
}

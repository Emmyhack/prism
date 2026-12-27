//! Sequence export formats (`docs/QUESTIONS.md`, "Export formats"): what a
//! sequence export writes, and the encoder each format uses, picked at run
//! time from the configured `FFmpeg` so a build without GPL components
//! still exports through platform encoders.

use super::ExportError;
use prism_media::{H264Encoder, lists_encoder};

/// A `ProRes` flavour, highest data rate first.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ProResFlavour {
    /// `ProRes` 4444 XQ (10-bit 4:4:4, the highest data rate).
    P4444Xq,
    /// `ProRes` 4444 (10-bit 4:4:4).
    P4444,
    /// `ProRes` 422 HQ.
    Hq,
    /// `ProRes` 422.
    Standard,
    /// `ProRes` 422 LT.
    Lt,
    /// `ProRes` 422 Proxy.
    Proxy,
}

impl ProResFlavour {
    /// The `-profile:v` value both `ProRes` encoders take.
    const fn profile(self) -> &'static str {
        match self {
            Self::P4444Xq => "4444xq",
            Self::P4444 => "4444",
            Self::Hq => "hq",
            Self::Standard => "standard",
            Self::Lt => "lt",
            Self::Proxy => "proxy",
        }
    }

    /// The pixel format `prores_ks` codes the flavour in.
    const fn pixel_format(self) -> &'static str {
        match self {
            Self::P4444Xq | Self::P4444 => "yuv444p10le",
            Self::Hq | Self::Standard | Self::Lt | Self::Proxy => "yuv422p10le",
        }
    }

    /// Whether Apple `VideoToolbox` is offered for the flavour: Prism
    /// drives it for 4:2:2 only.
    const fn videotoolbox(self) -> bool {
        !matches!(self, Self::P4444Xq | Self::P4444)
    }
}

/// An Avid `DNxHR` profile (`docs/QUESTIONS.md`, #581).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DnxhrProfile {
    /// `DNxHR` LB (low bandwidth, offline quality), 8-bit 4:2:2.
    Lb,
    /// `DNxHR` SQ (standard quality), 8-bit 4:2:2.
    Sq,
    /// `DNxHR` HQ (high quality), 8-bit 4:2:2.
    Hq,
    /// `DNxHR` HQX (high quality, 10-bit 4:2:2).
    Hqx,
    /// `DNxHR` 444 (10-bit 4:4:4).
    Dnx444,
}

impl DnxhrProfile {
    /// The `-profile:v` value `FFmpeg`'s `dnxhd` encoder takes.
    const fn profile(self) -> &'static str {
        match self {
            Self::Lb => "dnxhr_lb",
            Self::Sq => "dnxhr_sq",
            Self::Hq => "dnxhr_hq",
            Self::Hqx => "dnxhr_hqx",
            Self::Dnx444 => "dnxhr_444",
        }
    }

    /// The pixel format the profile codes.
    const fn pixel_format(self) -> &'static str {
        match self {
            Self::Lb | Self::Sq | Self::Hq => "yuv422p",
            Self::Hqx => "yuv422p10le",
            Self::Dnx444 => "yuv444p10le",
        }
    }
}

/// What a sequence export writes. H.264 in MP4 is the default.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ExportFormat {
    /// H.264 video and AAC audio in MP4.
    #[default]
    H264Mp4,
    /// H.265 (HEVC) video and AAC audio in MP4.
    H265Mp4,
    /// AV1 video and AAC audio in MP4 (#638).
    Av1Mp4,
    /// `ProRes` video and 24-bit PCM audio in `QuickTime` MOV.
    ProRes(ProResFlavour),
    /// Avid `DNxHR` video and 24-bit PCM audio in `QuickTime` MOV.
    Dnxhr(DnxhrProfile),
    /// VP9 video and Opus audio in `WebM`.
    Vp9WebM,
    /// The mix alone as 24-bit PCM WAV.
    Wav,
    /// The mix alone as 320 kb/s MP3.
    Mp3,
}

impl ExportFormat {
    /// Every format, in the order Studio lists them.
    pub const ALL: [Self; 17] = [
        Self::H264Mp4,
        Self::H265Mp4,
        Self::Av1Mp4,
        Self::ProRes(ProResFlavour::P4444Xq),
        Self::ProRes(ProResFlavour::P4444),
        Self::ProRes(ProResFlavour::Hq),
        Self::ProRes(ProResFlavour::Standard),
        Self::ProRes(ProResFlavour::Lt),
        Self::ProRes(ProResFlavour::Proxy),
        Self::Dnxhr(DnxhrProfile::Hqx),
        Self::Dnxhr(DnxhrProfile::Hq),
        Self::Dnxhr(DnxhrProfile::Sq),
        Self::Dnxhr(DnxhrProfile::Lb),
        Self::Dnxhr(DnxhrProfile::Dnx444),
        Self::Vp9WebM,
        Self::Wav,
        Self::Mp3,
    ];

    /// The name scripts and the command line use, such as `prores-hq`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::H264Mp4 => "h264",
            Self::H265Mp4 => "h265",
            Self::Av1Mp4 => "av1",
            Self::ProRes(ProResFlavour::P4444Xq) => "prores-4444xq",
            Self::ProRes(ProResFlavour::P4444) => "prores-4444",
            Self::ProRes(ProResFlavour::Hq) => "prores-hq",
            Self::ProRes(ProResFlavour::Standard) => "prores",
            Self::ProRes(ProResFlavour::Lt) => "prores-lt",
            Self::ProRes(ProResFlavour::Proxy) => "prores-proxy",
            Self::Dnxhr(DnxhrProfile::Lb) => "dnxhr-lb",
            Self::Dnxhr(DnxhrProfile::Sq) => "dnxhr-sq",
            Self::Dnxhr(DnxhrProfile::Hq) => "dnxhr-hq",
            Self::Dnxhr(DnxhrProfile::Hqx) => "dnxhr-hqx",
            Self::Dnxhr(DnxhrProfile::Dnx444) => "dnxhr-444",
            Self::Vp9WebM => "vp9",
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }

    /// The format named `id` (see [`Self::id`]); capitals are read as
    /// lowercase.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|format| format.id() == id)
    }

    /// How Studio names the format.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::H264Mp4 => "H.264 (MP4)",
            Self::H265Mp4 => "H.265 (MP4)",
            Self::Av1Mp4 => "AV1 (MP4)",
            Self::ProRes(ProResFlavour::P4444Xq) => "ProRes 4444 XQ (MOV)",
            Self::ProRes(ProResFlavour::P4444) => "ProRes 4444 (MOV)",
            Self::ProRes(ProResFlavour::Hq) => "ProRes 422 HQ (MOV)",
            Self::ProRes(ProResFlavour::Standard) => "ProRes 422 (MOV)",
            Self::ProRes(ProResFlavour::Lt) => "ProRes 422 LT (MOV)",
            Self::ProRes(ProResFlavour::Proxy) => "ProRes 422 Proxy (MOV)",
            Self::Dnxhr(DnxhrProfile::Lb) => "DNxHR LB (MOV)",
            Self::Dnxhr(DnxhrProfile::Sq) => "DNxHR SQ (MOV)",
            Self::Dnxhr(DnxhrProfile::Hq) => "DNxHR HQ (MOV)",
            Self::Dnxhr(DnxhrProfile::Hqx) => "DNxHR HQX 10-bit (MOV)",
            Self::Dnxhr(DnxhrProfile::Dnx444) => "DNxHR 444 10-bit (MOV)",
            Self::Vp9WebM => "VP9 (WebM)",
            Self::Wav => "WAV audio",
            Self::Mp3 => "MP3 audio",
        }
    }

    /// The file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::H264Mp4 | Self::H265Mp4 | Self::Av1Mp4 => "mp4",
            Self::ProRes(_) | Self::Dnxhr(_) => "mov",
            Self::Vp9WebM => "webm",
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }

    /// Whether the export is the mix alone, with no picture.
    #[must_use]
    pub const fn is_audio_only(self) -> bool {
        matches!(self, Self::Wav | Self::Mp3)
    }

    /// The `FFmpeg` muxer.
    pub(crate) const fn muxer(self) -> &'static str {
        match self {
            Self::H264Mp4 | Self::H265Mp4 | Self::Av1Mp4 => "mp4",
            Self::ProRes(_) | Self::Dnxhr(_) => "mov",
            Self::Vp9WebM => "webm",
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }

    /// Whether the container is `QuickTime`-style, taking `+faststart`, the
    /// `mov_text` subtitle codec and stream names as handler names.
    pub(crate) const fn is_quicktime(self) -> bool {
        matches!(
            self,
            Self::H264Mp4 | Self::H265Mp4 | Self::Av1Mp4 | Self::ProRes(_) | Self::Dnxhr(_)
        )
    }

    /// The audio encoder arguments; `kbps` applies to AAC and Opus.
    pub(crate) fn audio_arguments(self, kbps: u32) -> Vec<String> {
        let (codec, bitrate) = match self {
            Self::H264Mp4 | Self::H265Mp4 | Self::Av1Mp4 => ("aac", Some(kbps)),
            Self::ProRes(_) | Self::Dnxhr(_) | Self::Wav => ("pcm_s24le", None),
            Self::Vp9WebM => ("libopus", Some(kbps)),
            Self::Mp3 => ("libmp3lame", Some(320)),
        };
        let mut arguments = vec!["-c:a".to_owned(), codec.to_owned()];
        if let Some(kbps) = bitrate {
            arguments.extend(["-b:a".to_owned(), format!("{kbps}k")]);
        }
        arguments
    }

    /// The audio encoder this format needs that `listing` must offer.
    const fn audio_encoder(self) -> &'static str {
        match self {
            Self::H264Mp4 | Self::H265Mp4 | Self::Av1Mp4 => "aac",
            Self::ProRes(_) | Self::Dnxhr(_) | Self::Wav => "pcm_s24le",
            Self::Vp9WebM => "libopus",
            Self::Mp3 => "libmp3lame",
        }
    }

    /// The `-movflags +faststart` and `-f` arguments that end every encode.
    pub(crate) fn container_arguments(self) -> Vec<String> {
        let mut arguments = Vec::new();
        if self.is_quicktime() {
            arguments.extend(["-movflags".to_owned(), "+faststart".to_owned()]);
        }
        arguments.extend(["-f".to_owned(), self.muxer().to_owned()]);
        arguments
    }

    /// Checks that `listing` (`ffmpeg -encoders`) offers this format's
    /// audio encoder, and picks its video encoder (None for audio-only
    /// formats). H.264 uses `h264`, chosen as before.
    pub(crate) fn encoders(
        self,
        listing: &str,
        h264: impl FnOnce() -> Result<H264Encoder, ExportError>,
    ) -> Result<Option<VideoEncoder>, ExportError> {
        let missing = |wanted: &[&str]| ExportError::NoEncoder {
            format: self.label(),
            wanted: wanted.join(", "),
        };
        if !lists_encoder(listing, 'A', self.audio_encoder()) {
            return Err(missing(&[self.audio_encoder()]));
        }
        let candidates: &[VideoEncoder] = match self {
            Self::H264Mp4 => return h264().map(|encoder| Some(VideoEncoder::H264(encoder))),
            Self::Wav | Self::Mp3 => return Ok(None),
            Self::H265Mp4 => &[VideoEncoder::X265, VideoEncoder::HevcVideoToolbox],
            Self::Av1Mp4 => &[VideoEncoder::SvtAv1, VideoEncoder::AomAv1],
            Self::ProRes(flavour) if !flavour.videotoolbox() => &[VideoEncoder::ProResKs(flavour)],
            Self::ProRes(flavour) => &[
                VideoEncoder::ProResKs(flavour),
                VideoEncoder::ProResVideoToolbox(flavour),
            ],
            Self::Dnxhr(profile) => &[VideoEncoder::Dnxhd(profile)],
            Self::Vp9WebM => &[VideoEncoder::Vp9],
        };
        candidates
            .iter()
            .copied()
            .find(|encoder| lists_encoder(listing, 'V', encoder.ffmpeg_name()))
            .map(Some)
            .ok_or_else(|| {
                missing(
                    &candidates
                        .iter()
                        .map(|encoder| encoder.ffmpeg_name())
                        .collect::<Vec<_>>(),
                )
            })
    }
}

/// A video encoder a sequence export drives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VideoEncoder {
    /// An H.264 encoder (see [`H264Encoder`]).
    H264(H264Encoder),
    /// `libx265` (GPL; needs a GPL `FFmpeg` build).
    X265,
    /// Apple `VideoToolbox` HEVC.
    HevcVideoToolbox,
    /// `FFmpeg`'s own `ProRes` encoder (`prores_ks`, LGPL).
    ProResKs(ProResFlavour),
    /// Apple `VideoToolbox` `ProRes`.
    ProResVideoToolbox(ProResFlavour),
    /// `FFmpeg`'s own VC-3 encoder (`dnxhd`, LGPL) in a `DNxHR` profile.
    Dnxhd(DnxhrProfile),
    /// `libvpx-vp9` (BSD-3-Clause).
    Vp9,
    /// `libsvtav1`, SVT-AV1 (BSD-3-Clause-Clear).
    SvtAv1,
    /// `libaom-av1` (BSD-2-Clause).
    AomAv1,
}

impl VideoEncoder {
    const fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::H264(encoder) => encoder.ffmpeg_name(),
            Self::X265 => "libx265",
            Self::HevcVideoToolbox => "hevc_videotoolbox",
            Self::ProResKs(_) => "prores_ks",
            Self::ProResVideoToolbox(_) => "prores_videotoolbox",
            Self::Dnxhd(_) => "dnxhd",
            Self::Vp9 => "libvpx-vp9",
            Self::SvtAv1 => "libsvtav1",
            Self::AomAv1 => "libaom-av1",
        }
    }

    /// Encoder arguments at an average `kbps`; `ProRes` and `DNxHR` have a
    /// fixed data rate per flavour and ignore it.
    pub(crate) fn arguments(self, kbps: u32) -> Vec<String> {
        let bitrate = format!("{kbps}k");
        let name = self.ffmpeg_name();
        let arguments: Vec<&str> = match self {
            Self::H264(encoder) => return encoder.bitrate_arguments(kbps),
            // `hvc1` lets Apple players open HEVC in MP4.
            Self::X265 => vec![
                "-c:v",
                name,
                "-profile:v",
                "main",
                "-pix_fmt",
                "yuv420p",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error",
                "-b:v",
                &bitrate,
            ],
            Self::HevcVideoToolbox => vec![
                "-c:v",
                name,
                "-profile:v",
                "main",
                "-allow_sw",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-tag:v",
                "hvc1",
                "-b:v",
                &bitrate,
            ],
            Self::ProResKs(flavour) => vec![
                "-c:v",
                name,
                "-profile:v",
                flavour.profile(),
                "-pix_fmt",
                flavour.pixel_format(),
                "-vendor",
                "apl0",
            ],
            Self::ProResVideoToolbox(flavour) => vec![
                "-c:v",
                name,
                "-profile:v",
                flavour.profile(),
                "-pix_fmt",
                "p210le",
            ],
            Self::Dnxhd(profile) => vec![
                "-c:v",
                name,
                "-profile:v",
                profile.profile(),
                "-pix_fmt",
                profile.pixel_format(),
            ],
            Self::Vp9 => vec![
                "-c:v",
                name,
                "-pix_fmt",
                "yuv420p",
                "-deadline",
                "good",
                "-cpu-used",
                "4",
                "-row-mt",
                "1",
                "-b:v",
                &bitrate,
            ],
            Self::SvtAv1 => vec![
                "-c:v", name, "-pix_fmt", "yuv420p", "-preset", "8", "-b:v", &bitrate,
            ],
            Self::AomAv1 => vec![
                "-c:v",
                name,
                "-pix_fmt",
                "yuv420p",
                "-cpu-used",
                "6",
                "-row-mt",
                "1",
                "-b:v",
                &bitrate,
            ],
        };
        arguments.into_iter().map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{DnxhrProfile, ExportFormat, ProResFlavour, VideoEncoder};
    use crate::ExportError;
    use prism_media::H264Encoder;

    const EVERYTHING: &str = " V....D libx264  x\n V....D libx265  x\n V....D hevc_videotoolbox x\n \
        VFS... prores_ks x\n V....D prores_videotoolbox x\n V....D libvpx-vp9 x\n VFS..D dnxhd x\n \
        V....D libsvtav1 x\n V....D libaom-av1 x\n A....D aac x\n A....D pcm_s24le x\n A....D libopus x\n A....D libmp3lame x\n";

    fn pick(format: ExportFormat, listing: &str) -> Result<Option<VideoEncoder>, ExportError> {
        format.encoders(listing, || Ok(H264Encoder::X264))
    }

    #[test]
    fn ids_round_trip_and_ignore_case() {
        for format in ExportFormat::ALL {
            assert_eq!(ExportFormat::from_id(format.id()), Some(format));
        }
        assert_eq!(
            ExportFormat::from_id(" ProRes-HQ "),
            Some(ExportFormat::ProRes(ProResFlavour::Hq))
        );
        assert_eq!(
            ExportFormat::from_id("DNxHR-HQX"),
            Some(ExportFormat::Dnxhr(DnxhrProfile::Hqx))
        );
        assert_eq!(ExportFormat::from_id("dnxhd"), None);
        assert_eq!(ExportFormat::from_id("avi"), None);
        assert_eq!(ExportFormat::default(), ExportFormat::H264Mp4);
    }

    #[test]
    fn prefers_the_first_listed_encoder_and_falls_back() -> Result<(), ExportError> {
        assert_eq!(
            pick(ExportFormat::H265Mp4, EVERYTHING)?,
            Some(VideoEncoder::X265)
        );
        let no_gpl = EVERYTHING.replace("libx265", "gone");
        assert_eq!(
            pick(ExportFormat::H265Mp4, &no_gpl)?,
            Some(VideoEncoder::HevcVideoToolbox)
        );
        let prores = ExportFormat::ProRes(ProResFlavour::Lt);
        assert_eq!(
            pick(prores, EVERYTHING)?,
            Some(VideoEncoder::ProResKs(ProResFlavour::Lt))
        );
        let dnxhr = ExportFormat::Dnxhr(DnxhrProfile::Sq);
        assert_eq!(
            pick(dnxhr, EVERYTHING)?,
            Some(VideoEncoder::Dnxhd(DnxhrProfile::Sq))
        );
        let refused = pick(dnxhr, &EVERYTHING.replace("dnxhd", "gone"));
        assert!(
            matches!(&refused, Err(ExportError::NoEncoder { wanted, .. }) if wanted == "dnxhd"),
            "{refused:?}"
        );
        assert_eq!(pick(ExportFormat::Wav, EVERYTHING)?, None);
        // H.264 keeps its own detection; only AAC must be listed.
        let aac_only = " A....D aac x\n";
        assert_eq!(
            pick(ExportFormat::H264Mp4, aac_only)?,
            Some(VideoEncoder::H264(H264Encoder::X264))
        );
        Ok(())
    }

    #[test]
    fn a_missing_encoder_is_named() {
        let listing = EVERYTHING.replace("libmp3lame", "gone");
        let refused = pick(ExportFormat::Mp3, &listing);
        assert!(
            matches!(&refused, Err(ExportError::NoEncoder { wanted, .. }) if wanted == "libmp3lame"),
            "{refused:?}"
        );
        let listing = EVERYTHING
            .replace("libx265", "gone")
            .replace("hevc_videotoolbox", "gone");
        let refused = pick(ExportFormat::H265Mp4, &listing);
        assert!(
            matches!(&refused, Err(ExportError::NoEncoder { wanted, .. })
                if wanted == "libx265, hevc_videotoolbox"),
            "{refused:?}"
        );
    }

    #[test]
    fn arguments_match_each_format() {
        let joined = |arguments: Vec<String>| arguments.join(" ");
        assert_eq!(
            joined(VideoEncoder::ProResKs(ProResFlavour::Hq).arguments(9)),
            "-c:v prores_ks -profile:v hq -pix_fmt yuv422p10le -vendor apl0"
        );
        assert_eq!(
            joined(VideoEncoder::Dnxhd(DnxhrProfile::Lb).arguments(9)),
            "-c:v dnxhd -profile:v dnxhr_lb -pix_fmt yuv422p"
        );
        assert_eq!(
            joined(VideoEncoder::Dnxhd(DnxhrProfile::Hqx).arguments(9)),
            "-c:v dnxhd -profile:v dnxhr_hqx -pix_fmt yuv422p10le"
        );
        assert_eq!(
            joined(VideoEncoder::Dnxhd(DnxhrProfile::Dnx444).arguments(9)),
            "-c:v dnxhd -profile:v dnxhr_444 -pix_fmt yuv444p10le"
        );
        let dnxhr = ExportFormat::Dnxhr(DnxhrProfile::Hq);
        assert_eq!(dnxhr.extension(), "mov");
        assert_eq!(joined(dnxhr.audio_arguments(192)), "-c:a pcm_s24le");
        assert_eq!(
            joined(dnxhr.container_arguments()),
            "-movflags +faststart -f mov"
        );
        assert!(
            joined(VideoEncoder::X265.arguments(8000))
                .ends_with("-tag:v hvc1 -x265-params log-level=error -b:v 8000k")
        );
        assert_eq!(
            joined(ExportFormat::Mp3.audio_arguments(192)),
            "-c:a libmp3lame -b:a 320k"
        );
        assert_eq!(
            joined(ExportFormat::Wav.audio_arguments(192)),
            "-c:a pcm_s24le"
        );
        assert_eq!(
            joined(ExportFormat::Vp9WebM.audio_arguments(192)),
            "-c:a libopus -b:a 192k"
        );
        assert_eq!(
            joined(ExportFormat::ProRes(ProResFlavour::Proxy).container_arguments()),
            "-movflags +faststart -f mov"
        );
        assert_eq!(
            joined(ExportFormat::Vp9WebM.container_arguments()),
            "-f webm"
        );
    }

    #[test]
    fn av1_prefers_svt_and_prores_4444_needs_prores_ks() -> Result<(), ExportError> {
        assert_eq!(
            pick(ExportFormat::Av1Mp4, EVERYTHING)?,
            Some(VideoEncoder::SvtAv1)
        );
        let no_svt = EVERYTHING.replace("libsvtav1", "gone");
        assert_eq!(
            pick(ExportFormat::Av1Mp4, &no_svt)?,
            Some(VideoEncoder::AomAv1)
        );
        let neither = no_svt.replace("libaom-av1", "gone");
        assert!(matches!(
            pick(ExportFormat::Av1Mp4, &neither),
            Err(ExportError::NoEncoder { wanted, .. }) if wanted == "libsvtav1, libaom-av1"
        ));
        let four = ExportFormat::ProRes(ProResFlavour::P4444);
        assert_eq!(
            pick(four, EVERYTHING)?,
            Some(VideoEncoder::ProResKs(ProResFlavour::P4444))
        );
        // VideoToolbox alone cannot make 4444 here: Prism drives it for
        // 4:2:2 only.
        let toolbox_only = EVERYTHING.replace("prores_ks", "gone");
        assert!(pick(four, &toolbox_only).is_err());
        let arguments = VideoEncoder::ProResKs(ProResFlavour::P4444Xq).arguments(0);
        assert!(
            arguments
                .windows(2)
                .any(|pair| pair == ["-profile:v", "4444xq"])
        );
        assert!(
            arguments
                .windows(2)
                .any(|pair| pair == ["-pix_fmt", "yuv444p10le"])
        );
        assert_eq!(ExportFormat::Av1Mp4.extension(), "mp4");
        Ok(())
    }
}

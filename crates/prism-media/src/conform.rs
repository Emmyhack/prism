//! Conforming variable-frame-rate media (`docs/QUESTIONS.md`, "Variable
//! frame rate"). Phone and screen recordings often space their frames
//! unevenly. A conformed copy has one frame on every tick of a constant rate,
//! each the source frame nearest that moment, so frames sit at the same
//! times as before and clip ranges stay valid. Picture is `ProRes` 422 HQ and
//! sound is copied to 24-bit PCM in a MOV file. Like reversed renders, the
//! copy is cancellable, written beside the destination first, and never
//! replaces an existing file.

use super::{AtomicBool, Command, MediaError, Path, PathBuf, fs};
use prism_timeline::RationalTime;

/// Common constant frame rates, as frames per second (`count/scale`).
const STANDARD_RATES: [(i64, u32); 10] = [
    (24_000, 1001),
    (24, 1),
    (25, 1),
    (30_000, 1001),
    (30, 1),
    (48, 1),
    (50, 1),
    (60_000, 1001),
    (60, 1),
    (120, 1),
];

/// The standard frame rate nearest `rate` (frames per second), by ratio, so
/// 29.4 fps is 29.97 and 58 fps is 59.94. `None` for a rate that is not
/// positive.
#[must_use]
pub fn nearest_standard_rate(rate: RationalTime) -> Option<RationalTime> {
    if !rate.is_positive() {
        return None;
    }
    let observed = rate.as_seconds_f64();
    STANDARD_RATES
        .iter()
        .filter_map(|&(count, scale)| RationalTime::new(count, scale).ok())
        .min_by(|left, right| {
            let distance =
                |candidate: &RationalTime| (candidate.as_seconds_f64() / observed).ln().abs();
            distance(left).total_cmp(&distance(right))
        })
}

/// The rate to conform a stream to: its nominal rate when that is a standard
/// rate (phones record at one and drift below it on average), otherwise the
/// standard rate nearest its average.
#[must_use]
pub fn conform_rate(
    nominal: Option<RationalTime>,
    average: Option<RationalTime>,
) -> Option<RationalTime> {
    let standard = |rate: RationalTime| {
        STANDARD_RATES
            .iter()
            .any(|&(count, scale)| RationalTime::new(count, scale).is_ok_and(|known| known == rate))
    };
    match (nominal, average) {
        (Some(nominal), _) if standard(nominal) => Some(nominal),
        (_, Some(average)) => nearest_standard_rate(average),
        (Some(nominal), None) => nearest_standard_rate(nominal),
        (None, None) => None,
    }
}

/// A request to conform `source` to a constant `rate` in `output`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConformRequest {
    /// Original media.
    pub source: PathBuf,
    /// No-clobber destination (a `.mov` file).
    pub output: PathBuf,
    /// Constant frame rate of the copy, in frames per second.
    pub rate: RationalTime,
    /// Whether the source has sound to carry over.
    pub audio: bool,
}

/// Conforms media with an explicitly configured `FFmpeg`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FfmpegConformer {
    executable: PathBuf,
}

fn failed(stderr: impl Into<String>) -> MediaError {
    MediaError::Conform {
        stderr: stderr.into(),
    }
}

impl FfmpegConformer {
    /// Creates a conformer using an explicitly configured `FFmpeg` executable.
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// The `FFmpeg` arguments that write the conformed copy to `work`.
    fn arguments(request: &ConformRequest, work: &Path) -> Vec<std::ffi::OsString> {
        let rate = format!("{}/{}", request.rate.value(), request.rate.timescale());
        let mut arguments: Vec<std::ffi::OsString> = ["-v", "error", "-y", "-i"]
            .into_iter()
            .map(Into::into)
            .collect();
        arguments.push(request.source.clone().into_os_string());
        for argument in [
            "-map".to_owned(),
            "0:v:0".to_owned(),
            "-vf".to_owned(),
            format!("fps={rate}:round=near"),
            "-c:v".to_owned(),
            "prores_ks".to_owned(),
            "-profile:v".to_owned(),
            "3".to_owned(),
            "-pix_fmt".to_owned(),
            "yuv422p10le".to_owned(),
        ] {
            arguments.push(argument.into());
        }
        if request.audio {
            for argument in ["-map", "0:a:0", "-c:a", "pcm_s24le"] {
                arguments.push(argument.into());
            }
        } else {
            arguments.push("-an".into());
        }
        for argument in ["-f", "mov"] {
            arguments.push(argument.into());
        }
        arguments.push(work.as_os_str().to_owned());
        arguments
    }

    /// Writes the conformed copy and returns its path.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError`] for an invalid request, an existing destination,
    /// cancellation, or an `FFmpeg` failure; partial output is removed.
    pub fn render(
        &self,
        request: &ConformRequest,
        cancelled: &AtomicBool,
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
        if !request.rate.is_positive() {
            return Err(failed("the frame rate must be positive"));
        }
        let parent = request
            .output
            .parent()
            .filter(|parent| parent.is_dir())
            .ok_or_else(|| MediaError::InvalidProxyOutputParent(request.output.clone()))?;
        let work = parent.join(format!(
            ".{}.conform-{}.mov",
            request
                .output
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("conformed"),
            std::process::id()
        ));
        let mut command = Command::new(&self.executable);
        command.args(Self::arguments(request, &work));
        let result = super::reverse::run(&mut command, cancelled)
            .map_err(|error| match error {
                MediaError::ReverseRender { stderr } => failed(stderr),
                other => other,
            })
            .and_then(|()| {
                fs::hard_link(&work, &request.output).map_err(|error| {
                    if request.output.exists() {
                        MediaError::ProxyDestinationExists(request.output.clone())
                    } else {
                        failed(error.to_string())
                    }
                })
            });
        let _ = fs::remove_file(&work);
        result.map(|()| request.output.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{ConformRequest, FfmpegConformer, conform_rate, nearest_standard_rate};
    use prism_timeline::RationalTime;
    use std::path::{Path, PathBuf};

    #[test]
    fn rates_snap_to_the_nearest_standard_rate() -> Result<(), Box<dyn std::error::Error>> {
        let snap = |count: i64, scale: u32| -> Result<_, Box<dyn std::error::Error>> {
            nearest_standard_rate(RationalTime::new(count, scale)?).ok_or("no rate".into())
        };
        assert_eq!(snap(294, 10)?, RationalTime::new(30_000, 1001)?);
        assert_eq!(snap(30, 1)?, RationalTime::new(30, 1)?);
        assert_eq!(snap(58, 1)?, RationalTime::new(60_000, 1001)?);
        assert_eq!(snap(200, 9)?, RationalTime::new(24_000, 1001)?);
        assert_eq!(snap(25, 1)?, RationalTime::new(25, 1)?);
        assert!(nearest_standard_rate(RationalTime::ZERO).is_none());
        Ok(())
    }

    #[test]
    fn a_standard_nominal_rate_wins_over_the_average() -> Result<(), Box<dyn std::error::Error>> {
        let (thirty, drifted) = (RationalTime::new(30, 1)?, RationalTime::new(2980, 100)?);
        assert_eq!(conform_rate(Some(thirty), Some(drifted)), Some(thirty));
        // A timebase-like nominal rate says nothing: use the average.
        let ticks = RationalTime::new(90_000, 1)?;
        assert_eq!(
            conform_rate(Some(ticks), Some(drifted)),
            Some(RationalTime::new(30_000, 1001)?)
        );
        assert_eq!(conform_rate(None, None), None);
        Ok(())
    }

    #[test]
    fn the_copy_takes_the_nearest_frame_on_each_tick() -> Result<(), Box<dyn std::error::Error>> {
        let request = ConformRequest {
            source: PathBuf::from("/media/phone.mp4"),
            output: PathBuf::from("/media/phone.mov"),
            rate: RationalTime::new(30_000, 1001)?,
            audio: true,
        };
        let text = |request: &ConformRequest| {
            FfmpegConformer::arguments(request, Path::new("/media/work.mov"))
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            text(&request),
            "-v error -y -i /media/phone.mp4 -map 0:v:0 -vf fps=30000/1001:round=near \
             -c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le -map 0:a:0 -c:a pcm_s24le \
             -f mov /media/work.mov"
        );
        let silent = ConformRequest {
            audio: false,
            ..request
        };
        assert!(text(&silent).contains(" -an -f mov "));
        Ok(())
    }
}

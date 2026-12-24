//! Numbered image sequences (`docs/QUESTIONS.md`, "Image sequences"). One
//! frame picked from a folder of `shot_0001.png`, `shot_0002.png`, … names
//! the whole unbroken run around it. The run is rendered once, at a chosen
//! frame rate, into a `ProRes` 4444 MOV that keeps any transparency, and that
//! file is what the project uses, so preview, playback and export treat the
//! sequence as ordinary video. Like conformed copies, the render is
//! cancellable, written beside the destination first, and never replaces an
//! existing file.

use super::{AtomicBool, Command, MediaError, Path, PathBuf, fs};
use prism_timeline::RationalTime;

/// Picture formats a sequence may be made of.
const SEQUENCE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "tif", "tiff", "exr"];

/// An unbroken run of numbered pictures in one folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageSequence {
    /// The folder holding the pictures.
    pub folder: PathBuf,
    /// The name before the number, e.g. `shot_`.
    pub prefix: String,
    /// The name after the number, e.g. `.png`.
    pub suffix: String,
    /// Digits in each number, zero-padded (`0001` is 4).
    pub digits: usize,
    /// The first number in the run.
    pub first: u64,
    /// How many pictures the run holds.
    pub count: u64,
}

impl ImageSequence {
    /// The path of picture number `number`.
    #[must_use]
    pub fn frame_path(&self, number: u64) -> PathBuf {
        self.folder.join(format!(
            "{}{number:0width$}{}",
            self.prefix,
            self.suffix,
            width = self.digits
        ))
    }

    /// The `FFmpeg` input pattern naming every picture (`%` in the name is
    /// doubled so it stays literal).
    #[must_use]
    pub fn pattern(&self) -> PathBuf {
        self.folder.join(format!(
            "{}%0{}d{}",
            self.prefix.replace('%', "%%"),
            self.digits,
            self.suffix.replace('%', "%%")
        ))
    }

    /// A readable name for the run, e.g. `shot_[0001-0120].png`.
    #[must_use]
    pub fn display_name(&self) -> String {
        let last = self.first + self.count.saturating_sub(1);
        format!(
            "{}[{:0width$}-{last:0width$}]{}",
            self.prefix,
            self.first,
            self.suffix,
            width = self.digits
        )
    }
}

fn not_a_sequence(path: &Path, reason: &str) -> MediaError {
    MediaError::ImageSequence {
        reason: format!("{}: {reason}", path.display()),
    }
}

/// The unbroken run of numbered pictures that `picked` belongs to: the same
/// name before and after the number, the same number of digits, and every
/// number from the first to the last present.
///
/// # Errors
///
/// Returns [`MediaError::ImageSequence`] when `picked` is not a picture
/// with a number at the end of its name, its folder cannot be read, or the
/// run holds fewer than two pictures.
pub fn find_image_sequence(picked: &Path) -> Result<ImageSequence, MediaError> {
    let extension = picked
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            SEQUENCE_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
        .ok_or_else(|| not_a_sequence(picked, "not a PNG, JPEG, TIFF or EXR picture"))?;
    let stem = picked
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| not_a_sequence(picked, "the name is not readable"))?;
    let digits = stem.len() - stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return Err(not_a_sequence(picked, "the name does not end in a number"));
    }
    let prefix = stem[..stem.len() - digits].to_owned();
    let suffix = format!(".{extension}");
    let folder = picked
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let mut numbers = std::collections::BTreeSet::new();
    for entry in fs::read_dir(&folder)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(number) = name
            .strip_prefix(prefix.as_str())
            .and_then(|rest| rest.strip_suffix(suffix.as_str()))
            .filter(|number| {
                number.len() == digits && number.bytes().all(|byte| byte.is_ascii_digit())
            })
            .and_then(|number| number.parse::<u64>().ok())
        else {
            continue;
        };
        numbers.insert(number);
    }
    let picked_number: u64 = stem[stem.len() - digits..]
        .parse()
        .map_err(|_| not_a_sequence(picked, "the number is too large"))?;
    if !numbers.contains(&picked_number) {
        return Err(not_a_sequence(picked, "the picture is not in its folder"));
    }
    let mut first = picked_number;
    while first > 0 && numbers.contains(&(first - 1)) {
        first -= 1;
    }
    let mut last = picked_number;
    while numbers.contains(&(last + 1)) {
        last += 1;
    }
    let count = last - first + 1;
    if count < 2 {
        return Err(not_a_sequence(
            picked,
            "no numbered pictures follow or precede it",
        ));
    }
    Ok(ImageSequence {
        folder,
        prefix,
        suffix,
        digits,
        first,
        count,
    })
}

/// A request to render `sequence` at `rate` into `output`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageSequenceRequest {
    /// The pictures.
    pub sequence: ImageSequence,
    /// Frames per second the pictures are played at.
    pub rate: RationalTime,
    /// No-clobber destination (a `.mov` file).
    pub output: PathBuf,
}

/// Renders image sequences with an explicitly configured `FFmpeg`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FfmpegImageSequenceRenderer {
    executable: PathBuf,
}

impl FfmpegImageSequenceRenderer {
    /// Creates a renderer using an explicitly configured `FFmpeg` executable.
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// The `FFmpeg` arguments that write the movie to `work`.
    fn arguments(request: &ImageSequenceRequest, work: &Path) -> Vec<std::ffi::OsString> {
        let rate = format!("{}/{}", request.rate.value(), request.rate.timescale());
        let mut arguments: Vec<std::ffi::OsString> = vec![
            "-v".into(),
            "error".into(),
            "-y".into(),
            "-framerate".into(),
            rate.into(),
            "-start_number".into(),
            request.sequence.first.to_string().into(),
            "-i".into(),
            request.sequence.pattern().into_os_string(),
        ];
        for argument in [
            "-frames:v".to_owned(),
            request.sequence.count.to_string(),
            "-c:v".to_owned(),
            "prores_ks".to_owned(),
            "-profile:v".to_owned(),
            "4".to_owned(),
            "-pix_fmt".to_owned(),
            "yuva444p10le".to_owned(),
            "-f".to_owned(),
            "mov".to_owned(),
        ] {
            arguments.push(argument.into());
        }
        arguments.push(work.as_os_str().to_owned());
        arguments
    }

    /// Writes the movie and returns its path.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError`] for an existing destination, a missing folder,
    /// cancellation, or an `FFmpeg` failure; partial output is removed.
    pub fn render(
        &self,
        request: &ImageSequenceRequest,
        cancelled: &AtomicBool,
    ) -> Result<PathBuf, MediaError> {
        if request.output.exists() {
            return Err(MediaError::ProxyDestinationExists(request.output.clone()));
        }
        if !request.rate.is_positive() {
            return Err(not_a_sequence(
                &request.sequence.folder,
                "the frame rate must be positive",
            ));
        }
        let parent = request
            .output
            .parent()
            .filter(|parent| parent.is_dir())
            .ok_or_else(|| MediaError::InvalidProxyOutputParent(request.output.clone()))?;
        let work = parent.join(format!(
            ".{}.sequence-{}.mov",
            request
                .output
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("sequence"),
            std::process::id()
        ));
        let mut command = Command::new(&self.executable);
        command.args(Self::arguments(request, &work));
        let result = super::reverse::run(&mut command, cancelled)
            .map_err(|error| match error {
                MediaError::ReverseRender { stderr } => {
                    MediaError::ImageSequence { reason: stderr }
                }
                other => other,
            })
            .and_then(|()| {
                fs::hard_link(&work, &request.output).map_err(|error| {
                    if request.output.exists() {
                        MediaError::ProxyDestinationExists(request.output.clone())
                    } else {
                        MediaError::ImageSequence {
                            reason: error.to_string(),
                        }
                    }
                })
            });
        let _ = fs::remove_file(&work);
        result.map(|()| request.output.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{FfmpegImageSequenceRenderer, ImageSequenceRequest, find_image_sequence};
    use prism_timeline::RationalTime;
    use std::path::Path;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn folder(name: &str) -> TestResult<std::path::PathBuf> {
        let folder =
            std::env::temp_dir().join(format!("prism-sequence-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    #[test]
    fn a_picked_frame_names_its_unbroken_run() -> TestResult {
        let folder = folder("run")?;
        // 0003 to 0007 in a row, a gap, then 0009; other names around them.
        for name in [
            "shot_0003.png",
            "shot_0004.png",
            "shot_0005.png",
            "shot_0006.png",
            "shot_0007.png",
            "shot_0009.png",
            "shot_0005.jpg",
            "shot_05.png",
            "take_0004.png",
            "notes.txt",
        ] {
            std::fs::write(folder.join(name), b"")?;
        }
        let run = find_image_sequence(&folder.join("shot_0005.png"))?;
        assert_eq!(
            (run.prefix.as_str(), run.suffix.as_str()),
            ("shot_", ".png")
        );
        assert_eq!((run.digits, run.first, run.count), (4, 3, 5));
        assert_eq!(run.frame_path(7), folder.join("shot_0007.png"));
        assert_eq!(run.pattern(), folder.join("shot_%04d.png"));
        assert_eq!(run.display_name(), "shot_[0003-0007].png");
        // A frame on its own is no sequence; nor is a name with no number.
        assert!(find_image_sequence(&folder.join("shot_0009.png")).is_err());
        assert!(find_image_sequence(&folder.join("notes.txt")).is_err());
        std::fs::write(folder.join("still.png"), b"")?;
        assert!(find_image_sequence(&folder.join("still.png")).is_err());
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }

    #[test]
    fn a_percent_in_the_name_stays_literal() -> TestResult {
        let folder = folder("percent")?;
        for name in ["50%_1.tif", "50%_2.tif"] {
            std::fs::write(folder.join(name), b"")?;
        }
        let run = find_image_sequence(&folder.join("50%_1.tif"))?;
        assert_eq!(run.pattern(), folder.join("50%%_%01d.tif"));
        let request = ImageSequenceRequest {
            sequence: run,
            rate: RationalTime::new(24_000, 1001)?,
            output: folder.join("out.mov"),
        };
        let text = FfmpegImageSequenceRenderer::arguments(&request, Path::new("/work.mov"))
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.starts_with("-v error -y -framerate 24000/1001 -start_number 1 -i "),
            "{text}"
        );
        assert!(
            text.ends_with(
                " -frames:v 2 -c:v prores_ks -profile:v 4 -pix_fmt yuva444p10le -f mov /work.mov"
            ),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }
}

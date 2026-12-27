//! `FFmpeg` input arguments for one clip's source range.

use super::{ExportError, format_timestamp};
use prism_timeline::RationalTime;
use std::ffi::OsString;
use std::path::PathBuf;

/// Arguments opening `path` for `duration` from `source_start`. Still images
/// are one frame with no duration, so they loop for the whole range instead
/// of seeking (which would yield nothing past frame zero). Video is decoded
/// in hardware when chosen (`docs/QUESTIONS.md`, "Hardware decoding");
/// `FFmpeg` decodes a codec the hardware cannot in software.
pub(super) fn media_input(
    path: PathBuf,
    source_start: RationalTime,
    duration: RationalTime,
) -> Result<Vec<OsString>, ExportError> {
    let mut arguments = prism_media::hardware_decode_arguments(&path);
    if prism_media::is_still_image(&path) {
        arguments.extend([OsString::from("-loop"), OsString::from("1")]);
    } else {
        arguments.extend([
            OsString::from("-ss"),
            OsString::from(format_timestamp(source_start)?),
        ]);
    }
    arguments.extend([
        OsString::from("-t"),
        OsString::from(format_timestamp(duration)?),
        OsString::from("-i"),
        path.into_os_string(),
    ]);
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::media_input;
    use prism_timeline::RationalTime;
    use std::path::PathBuf;

    fn text(path: &str) -> Result<String, Box<dyn std::error::Error>> {
        Ok(media_input(
            PathBuf::from(path),
            RationalTime::new(3, 2)?,
            RationalTime::from_integer(2),
        )?
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" "))
    }

    #[test]
    fn still_images_loop_instead_of_seeking() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            text("/media/logo.PNG")?,
            "-loop 1 -t 2.000000000 -i /media/logo.PNG"
        );
        assert_eq!(
            text("/media/take.mp4")?,
            "-ss 1.500000000 -t 2.000000000 -i /media/take.mp4"
        );
        Ok(())
    }
}

//! Animated titles in export (`docs/QUESTIONS.md`, "Animated titles and
//! credit rolls"). A still title is drawn once and overlaid for its whole
//! window; an animated one is drawn at every export frame inside its window
//! by the same renderer the Program monitor uses, and the frames are kept
//! as a lossless clip with transparency (FFV1) that the export overlays
//! from the title's first frame.

#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use super::{ExportCancellation, ExportError};
use prism_project::{Title, TitleStyle};
use prism_render::{CpuFrame, render_styled_titles};
use prism_timeline::RationalTime;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// The export frames inside `[start, end)` at `frame_rate` frames a second:
/// the first frame's index and how many there are.
pub(super) fn frames_inside(
    start: RationalTime,
    end: RationalTime,
    frame_rate: RationalTime,
) -> Result<(i128, i128), ExportError> {
    // Frame k shows at k / rate, so the first at or after `time` is
    // ceil(time × rate).
    let first_at = |time: RationalTime| {
        let numerator = i128::from(time.value()) * i128::from(frame_rate.value());
        let denominator = i128::from(time.timescale()) * i128::from(frame_rate.timescale());
        if denominator <= 0 {
            return Err(ExportError::InvalidVideoSettings);
        }
        Ok(numerator.div_euclid(denominator) + i128::from(numerator.rem_euclid(denominator) != 0))
    };
    let first = first_at(start)?;
    Ok((first, (first_at(end)? - first).max(0)))
}

/// The time of export frame `index` at `frame_rate`.
pub(super) fn frame_time(
    index: i128,
    frame_rate: RationalTime,
) -> Result<RationalTime, ExportError> {
    let value = i64::try_from(index * i128::from(frame_rate.timescale()))
        .map_err(|_| ExportError::InvalidVideoSettings)?;
    let timescale =
        u32::try_from(frame_rate.value()).map_err(|_| ExportError::InvalidVideoSettings)?;
    RationalTime::new(value, timescale).map_err(|_| ExportError::InvalidVideoSettings)
}

/// Renders `title`'s frames at `frame_rate` into a lossless clip at `path`,
/// `size` pixels, through `ffmpeg`; returns the time of its first frame.
/// Frames that look the same as the one before are drawn only once.
///
/// # Errors
///
/// Returns an error when drawing fails, `FFmpeg` cannot write the clip, or
/// the export is cancelled.
pub(super) fn render_animated_title(
    ffmpeg: &Path,
    (title, style): (&Title, &TitleStyle),
    (width, height): (usize, usize),
    frame_rate: RationalTime,
    path: &Path,
    cancellation: Option<&ExportCancellation>,
) -> Result<RationalTime, ExportError> {
    let end = title
        .start
        .checked_add(title.duration)
        .map_err(|_| ExportError::InvalidVideoSettings)?;
    let (first, count) = frames_inside(title.start, end, frame_rate)?;
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{width}x{height}"))
        .arg("-framerate")
        .arg(format!("{}/{}", frame_rate.value(), frame_rate.timescale()))
        .args(["-i", "pipe:0", "-c:v", "ffv1", "-pix_fmt", "bgra", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let written = (|| -> Result<(), ExportError> {
        let mut input = child
            .stdin
            .take()
            .ok_or(ExportError::InvalidVideoSettings)?;
        let mut drawn: Option<(prism_project::TitleAnimationState, Vec<u8>)> = None;
        for index in first..first + count.max(1) {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            // A title shorter than a frame still gets one, at its start.
            let time = if count == 0 {
                title.start
            } else {
                frame_time(index, frame_rate)?
            };
            let state = style.animation.state_at(title.start, title.duration, time);
            if drawn
                .as_ref()
                .is_none_or(|(previous, _)| *previous != state)
            {
                let mut frame = CpuFrame::transparent(width, height)
                    .map_err(|_| ExportError::InvalidVideoSettings)?;
                render_styled_titles(&mut frame, &[(title, style.clone())], time)?;
                let bytes = frame
                    .pixels
                    .iter()
                    .flat_map(|pixel| [pixel.red, pixel.green, pixel.blue, pixel.alpha])
                    .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
                    .collect();
                drawn = Some((state, bytes));
            }
            if let Some((_, bytes)) = &drawn {
                input.write_all(bytes)?;
            }
        }
        Ok(())
    })();
    let output = child.wait_with_output()?;
    written?;
    if !output.status.success() {
        return Err(ExportError::Encoder {
            status: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    if count == 0 {
        Ok(title.start)
    } else {
        frame_time(first, frame_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_inside_a_window_start_on_the_export_grid() -> Result<(), Box<dyn std::error::Error>> {
        let thirty = RationalTime::from_integer(30);
        // 1.01 s to 2 s at 30 fps: frames 31 to 59.
        let window = frames_inside(
            RationalTime::new(101, 100)?,
            RationalTime::from_integer(2),
            thirty,
        )?;
        assert_eq!(window, (31, 29));
        assert_eq!(frame_time(31, thirty)?, RationalTime::new(31, 30)?);
        // NTSC: 1 s holds frames 0 to 29 at 30000/1001.
        let ntsc = RationalTime::new(30_000, 1_001)?;
        assert_eq!(
            frames_inside(RationalTime::ZERO, RationalTime::from_integer(1), ntsc)?,
            (0, 30)
        );
        assert_eq!(frame_time(30, ntsc)?, RationalTime::new(30_030, 30_000)?);
        Ok(())
    }
}

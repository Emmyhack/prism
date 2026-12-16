//! Captions at export (`docs/QUESTIONS.md`, "Captions"): burned into the
//! picture as timed overlays like titles, written beside the video as a
//! sidecar `.srt`, or both.

use super::ExportError;
use prism_core::TitleId;
use prism_project::{Caption, RgbaColor, Title, TitleAlignment, TitleFontWeight, write_srt};
use prism_render::{CpuFrame, render_titles};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Relative caption text size in preview and burn-in.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum CaptionSize {
    /// Four percent of the frame height.
    Small = 0,
    /// Five percent of the frame height.
    #[default]
    Standard = 1,
    /// Seven percent of the frame height.
    Large = 2,
}

/// Formatting shared by Program preview and burned-in captions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptionStyle {
    /// Relative text size.
    pub size: CaptionSize,
    /// Draw the translucent black background behind the text.
    pub background: bool,
    /// Horizontal placement within the title-safe area.
    pub alignment: TitleAlignment,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            size: CaptionSize::Standard,
            background: true,
            alignment: TitleAlignment::Center,
        }
    }
}

/// How an export carries the sequence's captions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CaptionExport {
    /// Draw captions into the picture.
    pub burn_in: bool,
    /// Write the captions as an `.srt` file beside the video.
    pub sidecar: bool,
    /// Formatting for burned-in captions.
    pub style: CaptionStyle,
}

/// Where the sidecar for `output` goes: the same name with `.srt`.
#[must_use]
pub fn sidecar_path(output: &Path) -> PathBuf {
    output.with_extension("srt")
}

/// Refuses an export whose sidecar would replace an existing file; called
/// before any work starts.
pub(super) fn check_sidecar(options: CaptionExport, output: &Path) -> Result<(), ExportError> {
    let path = sidecar_path(output);
    if options.sidecar && path.exists() {
        return Err(ExportError::SidecarExists(path));
    }
    Ok(())
}

/// Writes the sidecar after the video is in place; never replaces a file.
pub(super) fn write_sidecar(captions: &[Caption], output: &Path) -> Result<PathBuf, ExportError> {
    let path = sidecar_path(output);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                ExportError::SidecarExists(path.clone())
            } else {
                ExportError::Io(error)
            }
        })?;
    file.write_all(write_srt(captions).as_bytes())
        .map_err(ExportError::Io)?;
    Ok(path)
}

/// The title a caption is drawn as: white bold text on a translucent black
/// box, centred at the bottom of the title-safe area, sized to the frame,
/// shown for the caption's own time window. Export burns captions in with it
/// and Studio's Program preview draws them with it, so both match.
#[must_use]
pub fn caption_title(caption: &Caption, frame_height: usize) -> Title {
    caption_title_with_size(caption, frame_height, CaptionSize::Standard)
}

/// Builds the shared caption overlay at the chosen relative text size.
#[must_use]
pub fn caption_title_with_size(caption: &Caption, frame_height: usize, size: CaptionSize) -> Title {
    caption_title_with_style(
        caption,
        frame_height,
        CaptionStyle {
            size,
            ..CaptionStyle::default()
        },
    )
}

/// Builds the shared caption overlay using the requested style.
#[must_use]
pub fn caption_title_with_style(
    caption: &Caption,
    frame_height: usize,
    style: CaptionStyle,
) -> Title {
    let share = match style.size {
        CaptionSize::Small => 0.04,
        CaptionSize::Standard => 0.05,
        CaptionSize::Large => 0.07,
    };
    #[allow(clippy::cast_precision_loss)]
    let height = frame_height as f32;
    Title {
        id: TitleId::new(),
        text: caption.text.clone(),
        font_family: "Inter".to_owned(),
        font_size: (height * share).max(12.0),
        font_weight: TitleFontWeight::Bold,
        alignment: style.alignment,
        fill: RgbaColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            alpha: 1.0,
        },
        stroke: None,
        background: style.background.then_some(RgbaColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 0.6,
        }),
        start: caption.start,
        duration: caption.duration,
    }
}

/// One caption drawn onto a transparent frame of the export size.
pub(super) fn caption_layer(
    caption: &Caption,
    width: usize,
    height: usize,
    style: CaptionStyle,
) -> Result<CpuFrame, ExportError> {
    let mut frame =
        CpuFrame::transparent(width, height).map_err(|_| ExportError::InvalidVideoSettings)?;
    let title = caption_title_with_style(caption, height, style);
    render_titles(&mut frame, std::slice::from_ref(&title), caption.start)?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::CaptionId;
    use prism_timeline::RationalTime;

    /// Rows that hold any caption pixel.
    fn drawn_rows(frame: &CpuFrame) -> Vec<usize> {
        (0..frame.height)
            .filter(|y| (0..frame.width).any(|x| frame.pixels[y * frame.width + x].alpha > 0.0))
            .collect()
    }

    fn caption(text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::ZERO,
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
            words: Vec::new(),
        }
    }

    #[test]
    fn captions_sit_in_the_lower_part_of_the_frame() -> Result<(), Box<dyn std::error::Error>> {
        let frame = caption_layer(&caption("Hello there"), 320, 180, CaptionStyle::default())?;
        let rows = drawn_rows(&frame);
        let first = rows.first().copied().ok_or("nothing drawn")?;
        assert!(first > 180 * 2 / 3, "starts in the lower third: {first}");
        let two = caption_layer(&caption("Hello\nthere"), 320, 180, CaptionStyle::default())?;
        assert!(drawn_rows(&two).len() > rows.len(), "two lines are taller");
        let small = caption_layer(
            &caption("Hello"),
            640,
            480,
            CaptionStyle {
                size: CaptionSize::Small,
                ..CaptionStyle::default()
            },
        )?;
        let large = caption_layer(
            &caption("Hello"),
            640,
            480,
            CaptionStyle {
                size: CaptionSize::Large,
                ..CaptionStyle::default()
            },
        )?;
        assert!(drawn_rows(&large).len() > drawn_rows(&small).len());
        let no_background = caption_layer(
            &caption("Hello there"),
            320,
            180,
            CaptionStyle {
                background: false,
                ..CaptionStyle::default()
            },
        )?;
        let visible_pixels = |frame: &CpuFrame| {
            frame
                .pixels
                .iter()
                .filter(|pixel| pixel.alpha > 0.0)
                .count()
        };
        assert!(visible_pixels(&no_background) < visible_pixels(&frame));

        Ok(())
    }
    #[test]
    fn caption_alignment_moves_the_drawn_text_horizontally() -> Result<(), ExportError> {
        let caption = caption("Alignment");
        let left_edge = |alignment| -> Result<usize, ExportError> {
            let frame = caption_layer(
                &caption,
                320,
                180,
                CaptionStyle {
                    alignment,
                    ..CaptionStyle::default()
                },
            )?;
            frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .map(|(index, _)| index % frame.width)
                .min()
                .ok_or(ExportError::InvalidVideoSettings)
        };
        let left = left_edge(TitleAlignment::Left)?;
        let center = left_edge(TitleAlignment::Center)?;
        let right = left_edge(TitleAlignment::Right)?;
        assert!(left < center && center < right);
        Ok(())
    }
}

//! Captions at export (`docs/QUESTIONS.md`, "Captions"): burned into the
//! picture as timed overlays like titles, written beside the video as a
//! sidecar `.srt` or `.vtt`, or both.

use super::ExportError;
use prism_core::SequenceId;
use prism_core::TitleId;
pub use prism_project::CaptionStyle;
use prism_project::{
    Caption, CaptionPlacement, Project, Title, TitleAlignment, TitleFontWeight, TitleShadow,
    TitleStroke, TitleStyle, write_srt, write_webvtt,
};
#[cfg(test)]
use prism_render::{CpuFrame, render_styled_titles};
use prism_render::{TITLE_BACKGROUND_PADDING_EM, TITLE_SAFE_INSET, title_text_height};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The three sizes Studio offered before caption styles; still read from
/// older view preferences.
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

impl CaptionSize {
    /// The text height as a share of the frame height.
    #[must_use]
    pub const fn share(self) -> f32 {
        match self {
            Self::Small => 0.04,
            Self::Standard => 0.05,
            Self::Large => 0.07,
        }
    }
}

/// The style the older size, box and alignment settings describe.
#[must_use]
pub fn legacy_caption_style(
    size: CaptionSize,
    background: bool,
    alignment: TitleAlignment,
) -> CaptionStyle {
    CaptionStyle {
        size: size.share(),
        background: if background {
            CaptionStyle::STANDARD.background
        } else {
            None
        },
        alignment,
        ..CaptionStyle::STANDARD
    }
}

/// The file format of a caption sidecar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CaptionSidecar {
    /// `SubRip`, `.srt`.
    #[default]
    Srt,
    /// `WebVTT`, `.vtt`, as web players and most platforms read it.
    WebVtt,
}

impl CaptionSidecar {
    /// The file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::WebVtt => "vtt",
        }
    }

    /// The format a caption file's extension names: `.vtt` is `WebVTT`,
    /// anything else `SubRip`.
    #[must_use]
    pub fn for_path(path: &Path) -> Self {
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("vtt"))
        {
            Self::WebVtt
        } else {
            Self::Srt
        }
    }

    /// The captions written in this format.
    #[must_use]
    pub fn write(self, captions: &[Caption]) -> String {
        match self {
            Self::Srt => write_srt(captions),
            Self::WebVtt => write_webvtt(captions),
        }
    }
}

/// How an export carries the sequence's captions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptionExport {
    /// Draw captions into the picture.
    pub burn_in: bool,
    /// Write the captions as a file beside the video.
    pub sidecar: bool,
    /// The sidecar's format.
    pub sidecar_format: CaptionSidecar,
    /// Embed each caption track as a subtitle stream in the file
    /// (`docs/QUESTIONS.md`, "Embedded captions").
    pub embed: bool,
    /// The caption tracks, by index, that get a caption file and a subtitle
    /// stream; None for every track (`docs/QUESTIONS.md`, "Caption tracks
    /// on export"). Burn-in always draws the active track and any shown
    /// with it.
    pub tracks: Option<Vec<usize>>,
    /// Formatting for burned-in captions.
    pub style: CaptionStyle,
}

impl CaptionExport {
    /// Whether the track at `index` gets a caption file and a subtitle
    /// stream.
    #[must_use]
    pub fn includes(&self, index: usize) -> bool {
        self.tracks
            .as_ref()
            .is_none_or(|tracks| tracks.contains(&index))
    }
}

/// Where the sidecar for `output` goes: the same name with the format's
/// extension.
#[must_use]
pub fn sidecar_path(output: &Path, format: CaptionSidecar) -> PathBuf {
    output.with_extension(format.extension())
}

/// A track name as a file name part: letters, digits, `-` and `_`, with
/// spaces as `-`.
fn track_tag(name: &str) -> String {
    let mut tag = String::new();
    for character in name.chars() {
        if character.is_alphanumeric() || character == '-' || character == '_' {
            tag.push(character);
        } else if character.is_whitespace() && !tag.ends_with('-') {
            tag.push('-');
        }
    }
    tag.trim_matches('-').to_owned()
}

/// The caption files an export writes beside `output`, with their captions.
/// A sequence with one caption track writes [`sidecar_path`]. With several
/// (`docs/QUESTIONS.md`, "Caption tracks"), each track with captions gets
/// its own file named after it, such as `Film.English.vtt`. Only the
/// tracks `options` includes are written.
#[must_use]
pub fn sidecar_files(
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
    options: &CaptionExport,
) -> Vec<(PathBuf, Vec<Caption>)> {
    let format = options.sidecar_format;
    let tracks = project.caption_tracks(sequence_id);
    if tracks.tracks.len() <= 1 {
        if !options.includes(0) {
            return Vec::new();
        }
        return vec![(
            sidecar_path(output, format),
            project.captions(sequence_id).to_vec(),
        )];
    }
    let mut used = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for (index, track) in tracks.tracks.into_iter().enumerate() {
        if track.captions.is_empty() || !options.includes(index) {
            continue;
        }
        let mut tag = track_tag(&track.name);
        if tag.is_empty() || !used.insert(tag.to_lowercase()) {
            tag = format!("{tag}-{}", index + 1);
            tag = tag.trim_start_matches('-').to_owned();
            used.insert(tag.to_lowercase());
        }
        let path = output.with_extension(format!("{tag}.{}", format.extension()));
        files.push((path, track.captions));
    }
    files
}

/// Refuses an export that names a caption track the sequence does not have,
/// or whose caption files would replace an existing file; called before any
/// work starts.
pub(super) fn check_sidecar(
    options: &CaptionExport,
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
) -> Result<(), ExportError> {
    let count = project.caption_tracks(sequence_id).tracks.len();
    if let Some(&index) = options
        .tracks
        .iter()
        .flatten()
        .find(|&&index| index >= count)
    {
        return Err(ExportError::UnknownCaptionTrack(index));
    }
    if !options.sidecar {
        return Ok(());
    }
    match sidecar_files(project, sequence_id, output, options)
        .into_iter()
        .find(|(path, _)| path.exists())
    {
        Some((path, _)) => Err(ExportError::SidecarExists(path)),
        None => Ok(()),
    }
}

/// Writes the caption files after the video is in place; never replaces a
/// file.
pub(super) fn write_sidecar(
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
    options: &CaptionExport,
) -> Result<Vec<PathBuf>, ExportError> {
    sidecar_files(project, sequence_id, output, options)
        .into_iter()
        .map(|(path, captions)| {
            write_new(&path, &options.sidecar_format.write(&captions))?;
            Ok(path)
        })
        .collect()
}

/// Writes `text` to a file that must not exist yet.
fn write_new(path: &Path, text: &str) -> Result<(), ExportError> {
    let path = path.to_path_buf();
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
    file.write_all(text.as_bytes()).map_err(ExportError::Io)?;
    Ok(())
}

/// The title a caption is drawn as in the standard style.
#[must_use]
pub fn caption_title(caption: &Caption, frame_height: usize) -> Title {
    caption_overlay(caption, frame_height, CaptionStyle::STANDARD).0
}

/// How far a caption's shadow falls and how soft it is, in ems.
const SHADOW_DISTANCE_EM: f32 = 0.08;
const SHADOW_SOFTNESS_EM: f32 = 0.06;

/// The title and title style a caption is drawn with: text sized to the
/// frame, placed in the title-safe area, shown for the caption's own time
/// window. Export burns captions in with it and Studio's Program preview
/// draws them with it, so both match.
#[must_use]
pub fn caption_overlay(
    caption: &Caption,
    frame_height: usize,
    style: CaptionStyle,
) -> (Title, TitleStyle) {
    #[allow(clippy::cast_precision_loss)]
    let height = frame_height as f32;
    let font_size = (height * style.size).max(12.0);
    let title = Title {
        id: TitleId::new(),
        text: caption.text.clone(),
        font_family: style.font.name().to_owned(),
        font_size,
        font_weight: if style.bold {
            TitleFontWeight::Bold
        } else {
            TitleFontWeight::Regular
        },
        alignment: style.alignment,
        fill: style.fill,
        stroke: style.outline.map(|outline| TitleStroke {
            color: outline.color,
            width: outline.width * font_size,
        }),
        background: style.background,
        start: caption.start,
        duration: caption.duration,
    };
    let mut title_style = TitleStyle {
        italic: style.italic,
        all_caps: style.all_caps,
        shadow: style.shadow.map(|color| TitleShadow {
            color,
            distance: (SHADOW_DISTANCE_EM * font_size).min(200.0),
            angle: 45.0,
            softness: (SHADOW_SOFTNESS_EM * font_size).min(50.0),
        }),
        ..TitleStyle::DEFAULT
    };
    title_style.offset[1] = placement_offset(&title, &title_style, height, style);
    (title, title_style)
}

/// The vertical offset, as a share of the frame, that moves a block the
/// renderer anchors at the bottom of the safe area to the chosen place.
fn placement_offset(
    title: &Title,
    title_style: &TitleStyle,
    height: f32,
    style: CaptionStyle,
) -> f32 {
    if style.placement == CaptionPlacement::Bottom || height <= 0.0 {
        return 0.0;
    }
    let Ok(block) = title_text_height(title, title_style) else {
        return 0.0;
    };
    let padding = if style.background.is_some() {
        title.font_size * TITLE_BACKGROUND_PADDING_EM
    } else {
        0.0
    };
    let bottom = height * (1.0 - TITLE_SAFE_INSET);
    let top = match style.placement {
        CaptionPlacement::Top => height * TITLE_SAFE_INSET + padding,
        _ => (height - block) * 0.5,
    };
    (top + block - bottom) / height
}

/// Space between the active track's caption and the one shown with it, in
/// ems.
const SHOWN_WITH_GAP_EM: f32 = 0.3;

/// Every caption overlay a sequence shows in Program and burn-in: the
/// active track's captions, then those of the track shown with it
/// (`docs/QUESTIONS.md`, "Two caption tracks at once"). Each caption uses
/// its own style when it has one (`docs/QUESTIONS.md`, "Caption styles for
/// one caption"), then its track's, then the sequence's, then `style`
/// (`docs/QUESTIONS.md`, "Caption track styles").
#[must_use]
pub fn caption_overlays(
    project: &Project,
    sequence_id: SequenceId,
    frame_height: usize,
    style: CaptionStyle,
) -> Vec<(Title, TitleStyle)> {
    let sequence_style = project.caption_style(sequence_id).unwrap_or(style);
    let track_style = |index: Option<usize>| {
        index
            .and_then(|index| project.caption_track_style(sequence_id, index))
            .unwrap_or(sequence_style)
    };
    let (_, active_index) = project.caption_track_names(sequence_id);
    let active_style = track_style(Some(active_index));
    let active = project.captions(sequence_id);
    let placements: Vec<CaptionPlacement> = active
        .iter()
        .map(|caption| caption.style.unwrap_or(active_style).placement)
        .collect();
    let mut overlays: Vec<_> = active
        .iter()
        .map(|caption| {
            caption_overlay(caption, frame_height, caption.style.unwrap_or(active_style))
        })
        .collect();
    let shown_style = track_style(project.caption_track_shown_with(sequence_id));
    let beside = Beside {
        captions: active,
        overlays: &overlays,
        placements: &placements,
    };
    let shown: Vec<_> = project
        .shown_with_captions(sequence_id)
        .unwrap_or_default()
        .iter()
        .map(|caption| {
            let style = caption.style.unwrap_or(shown_style);
            shown_with_overlay(caption, &beside, frame_height, style)
        })
        .collect();
    overlays.extend(shown);
    overlays
}

/// The active track's captions as drawn, for the track shown with it to
/// make room beside.
struct Beside<'a> {
    captions: &'a [Caption],
    overlays: &'a [(Title, TitleStyle)],
    placements: &'a [CaptionPlacement],
}

/// A caption of the track shown with the active one: beside the tallest
/// active caption on screen with it, above it (below for top placement),
/// or in the usual place when none is.
fn shown_with_overlay(
    caption: &Caption,
    active: &Beside<'_>,
    frame_height: usize,
    style: CaptionStyle,
) -> (Title, TitleStyle) {
    let (title, mut title_style) = caption_overlay(caption, frame_height, style);
    let end = caption.end().unwrap_or(caption.start);
    // Only an active caption placed like this one has to make room.
    let beside = active
        .captions
        .iter()
        .zip(active.overlays)
        .zip(active.placements)
        .filter(|((other, _), placement)| {
            **placement == style.placement
                && other.start < end
                && other.end().is_ok_and(|e| e > caption.start)
        })
        .filter_map(|((_, (other, other_style)), _)| {
            Some((
                title_text_height(other, other_style).ok()?,
                other_style.offset[1],
            ))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    #[allow(clippy::cast_precision_loss)]
    let height = frame_height as f32;
    let Some((block, offset)) = beside.filter(|_| height > 0.0) else {
        return (title, title_style);
    };
    let padding = if style.background.is_some() {
        title.font_size * TITLE_BACKGROUND_PADDING_EM
    } else {
        0.0
    };
    let space = 2.0 * padding + title.font_size * SHOWN_WITH_GAP_EM;
    title_style.offset[1] = if style.placement == CaptionPlacement::Top {
        let own = title_text_height(&title, &title_style).unwrap_or(0.0);
        offset + (own + space) / height
    } else {
        offset - (block + space) / height
    };
    (title, title_style)
}

/// One caption drawn onto a transparent frame of the export size.
#[cfg(test)]
fn caption_layer(
    caption: &Caption,
    width: usize,
    height: usize,
    style: CaptionStyle,
) -> Result<CpuFrame, ExportError> {
    let mut frame =
        CpuFrame::transparent(width, height).map_err(|_| ExportError::InvalidVideoSettings)?;
    let (title, title_style) = caption_overlay(caption, height, style);
    render_styled_titles(&mut frame, &[(&title, title_style)], caption.start)?;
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

    fn project() -> (Project, SequenceId) {
        let mut project = Project::new("Sidecars");
        let id = SequenceId::new();
        project.sequences.insert(
            id,
            prism_project::Sequence {
                id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        (project, id)
    }

    /// Top and bottom rows a set of overlays draws on a 320 × 180 frame.
    fn drawn_span(
        overlays: &[(Title, TitleStyle)],
    ) -> Result<(usize, usize), Box<dyn std::error::Error>> {
        let mut frame = CpuFrame::transparent(320, 180)?;
        let pairs: Vec<_> = overlays
            .iter()
            .map(|(title, style)| (title, style.clone()))
            .collect();
        render_styled_titles(&mut frame, &pairs, RationalTime::ZERO)?;
        let rows = drawn_rows(&frame);
        Ok((
            rows.first().copied().ok_or("nothing drawn")?,
            rows.last().copied().ok_or("nothing drawn")?,
        ))
    }

    #[test]
    fn a_second_track_stacks_beside_the_active_one() -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, sequence_id) = project();
        project.set_captions(sequence_id, vec![caption("Hello")]);
        project.add_caption_track(sequence_id, "Second")?;
        project.set_captions(sequence_id, vec![caption("Hola")]);
        project.select_caption_track(sequence_id, 0)?;
        let alone = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        assert_eq!(alone.len(), 1, "the other track is hidden until shown");
        let (_, bottom) = drawn_span(&alone)?;

        project.show_caption_track_with(sequence_id, Some(1))?;
        let both = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        assert_eq!(both.len(), 2);
        assert_eq!(both[1].0.text, "Hola");
        let (active_top, active_bottom) = drawn_span(&both[..1])?;
        let (second_top, second_bottom) = drawn_span(&both[1..])?;
        assert_eq!(active_bottom, bottom, "the active caption stays put");
        assert!(
            second_bottom < active_top,
            "above it: {second_bottom} < {active_top}"
        );
        assert!(second_top > 60, "still near the bottom: {second_top}");

        // With top placement the second track goes below.
        project.set_caption_style(
            sequence_id,
            Some(CaptionStyle {
                placement: CaptionPlacement::Top,
                ..CaptionStyle::STANDARD
            }),
        );
        let top = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        let (_, active_bottom) = drawn_span(&top[..1])?;
        let (second_top, _) = drawn_span(&top[1..])?;
        assert!(
            second_top > active_bottom,
            "below it: {second_top} > {active_bottom}"
        );

        // A caption with no active caption beside it keeps the usual place.
        let mut late = caption("Later");
        late.start = RationalTime::from_integer(5);
        project.set_track_captions(sequence_id, 1, vec![late])?;
        let lone = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        assert!((lone[1].1.offset[1] - lone[0].1.offset[1]).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn each_track_draws_in_its_own_style() -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, sequence_id) = project();
        project.set_captions(sequence_id, vec![caption("Hello")]);
        project.add_caption_track(sequence_id, "Second")?;
        project.set_captions(sequence_id, vec![caption("Hola")]);
        project.select_caption_track(sequence_id, 0)?;
        project.show_caption_track_with(sequence_id, Some(1))?;
        let small = CaptionStyle {
            size: 0.03,
            italic: true,
            ..CaptionStyle::STANDARD
        };
        project.set_caption_track_style(sequence_id, 1, Some(small))?;
        let tall = caption_overlays(&project, sequence_id, 1080, CaptionStyle::STANDARD);
        assert!(
            tall[1].0.font_size < tall[0].0.font_size,
            "the second track is smaller: {} < {}",
            tall[1].0.font_size,
            tall[0].0.font_size
        );
        let both = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        let (active_top, _) = drawn_span(&both[..1])?;
        let (_, second_bottom) = drawn_span(&both[1..])?;
        assert!(second_bottom < active_top, "still stacked above");

        // Placed at the top, it leaves the active caption alone and takes
        // the top of the picture.
        let top = CaptionStyle {
            placement: CaptionPlacement::Top,
            ..small
        };
        project.set_caption_track_style(sequence_id, 1, Some(top))?;
        let apart = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        let (second_top, _) = drawn_span(&apart[1..])?;
        assert!(second_top < 40, "at the top: {second_top}");
        Ok(())
    }

    #[test]
    fn a_caption_with_its_own_style_draws_in_it() -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, sequence_id) = project();
        let own = CaptionStyle {
            size: 0.03,
            placement: CaptionPlacement::Top,
            ..CaptionStyle::STANDARD
        };
        let mut styled = caption("Styled");
        styled.style = Some(own);
        let mut plain = caption("Plain");
        plain.start = RationalTime::from_integer(5);
        project.set_captions(sequence_id, vec![styled, plain]);
        project.set_caption_track_style(sequence_id, 0, Some(CaptionStyle::PRESETS[1].1))?;
        let tall = caption_overlays(&project, sequence_id, 1080, CaptionStyle::STANDARD);
        assert!(
            tall[0].0.font_size < tall[1].0.font_size,
            "its own size wins over the track's"
        );
        let (top, _) =
            drawn_span(&caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD)[..1])?;
        assert!(top < 40, "and its own placement: {top}");

        // A second-track caption placed at the bottom no longer makes room
        // for the active caption placed at the top.
        project.add_caption_track(sequence_id, "Second")?;
        project.set_captions(sequence_id, vec![caption("Hola")]);
        project.select_caption_track(sequence_id, 0)?;
        project.show_caption_track_with(sequence_id, Some(1))?;
        project.set_caption_track_style(sequence_id, 0, None)?;
        let both = caption_overlays(&project, sequence_id, 180, CaptionStyle::STANDARD);
        let alone = caption_overlay(&caption("Hola"), 180, CaptionStyle::STANDARD);
        assert!((both[2].1.offset[1] - alone.1.offset[1]).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn each_caption_track_gets_a_sidecar_named_after_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let (mut project, sequence_id) = project();
        project.set_captions(sequence_id, vec![caption("Hello")]);
        project.rename_caption_track(sequence_id, 0, "English (UK)")?;
        project.add_caption_track(sequence_id, "Empty")?;
        project.add_caption_track(sequence_id, "English UK")?;
        project.set_captions(sequence_id, vec![caption("Hiya")]);
        project.add_caption_track(sequence_id, "日本語")?;
        project.set_captions(sequence_id, vec![caption("こんにちは")]);
        let files = sidecar_files(
            &project,
            sequence_id,
            Path::new("out/Film.mp4"),
            &CaptionExport {
                sidecar_format: CaptionSidecar::WebVtt,
                ..CaptionExport::default()
            },
        );
        let names: Vec<_> = files
            .iter()
            .map(|(path, captions)| {
                (
                    path.to_string_lossy().into_owned(),
                    captions[0].text.clone(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("out/Film.English-UK.vtt".to_owned(), "Hello".to_owned()),
                ("out/Film.English-UK-3.vtt".to_owned(), "Hiya".to_owned()),
                ("out/Film.日本語.vtt".to_owned(), "こんにちは".to_owned()),
            ],
            "empty tracks are skipped and clashing names numbered"
        );
        Ok(())
    }

    #[test]
    fn an_export_writes_only_the_chosen_caption_tracks() -> Result<(), Box<dyn std::error::Error>> {
        let (mut project, sequence_id) = project();
        project.set_captions(sequence_id, vec![caption("Hello")]);
        let output = Path::new("out/Film.mp4");
        let only = |tracks: Vec<usize>| CaptionExport {
            sidecar: true,
            tracks: Some(tracks),
            ..CaptionExport::default()
        };
        // One track: its file, or none when it is left out.
        assert_eq!(
            sidecar_files(&project, sequence_id, output, &only(vec![0])).len(),
            1
        );
        assert!(sidecar_files(&project, sequence_id, output, &only(Vec::new())).is_empty());

        project.add_caption_track(sequence_id, "Draft")?;
        project.set_captions(sequence_id, vec![caption("Rough")]);
        project.add_caption_track(sequence_id, "Español")?;
        project.set_captions(sequence_id, vec![caption("Hola")]);
        let names = |options: &CaptionExport| -> Vec<String> {
            sidecar_files(&project, sequence_id, output, options)
                .into_iter()
                .map(|(path, _)| path.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            names(&only(vec![2, 0])),
            ["out/Film.Captions.srt", "out/Film.Español.srt"],
            "track order, whatever the list's order"
        );
        assert_eq!(names(&CaptionExport::default()).len(), 3);
        let embedded: Vec<String> =
            crate::embedded_tracks(&project, sequence_id, &only(vec![0, 1]))
                .into_iter()
                .map(|track| track.name)
                .collect();
        assert_eq!(
            embedded,
            ["Captions", "Draft"],
            "the active track is left out"
        );

        // A track the sequence does not have is refused before any work.
        assert!(matches!(
            check_sidecar(&only(vec![0, 3]), &project, sequence_id, output),
            Err(ExportError::UnknownCaptionTrack(3))
        ));
        let embed_only = CaptionExport {
            embed: true,
            tracks: Some(vec![5]),
            ..CaptionExport::default()
        };
        assert!(matches!(
            check_sidecar(&embed_only, &project, sequence_id, output),
            Err(ExportError::UnknownCaptionTrack(5))
        ));
        check_sidecar(
            &only(vec![1]),
            &project,
            sequence_id,
            Path::new("missing/Film.mp4"),
        )?;
        Ok(())
    }

    fn caption(text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::ZERO,
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }
    }

    #[test]
    fn webvtt_sidecars_sit_beside_the_video_and_never_replace_a_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!(
            "prism-vtt-{:?}-{}",
            CaptionId::new(),
            std::process::id()
        ));
        std::fs::create_dir_all(&folder)?;
        let output = folder.join("film.mp4");
        let options = CaptionExport {
            sidecar: true,
            sidecar_format: CaptionSidecar::WebVtt,
            ..CaptionExport::default()
        };
        let (mut project, sequence_id) = project();
        project.set_captions(sequence_id, vec![caption("Hi")]);
        check_sidecar(&options, &project, sequence_id, &output)?;
        let paths = write_sidecar(&project, sequence_id, &output, &options)?;
        assert_eq!(paths, [folder.join("film.vtt")]);
        let path = &paths[0];
        assert_eq!(
            std::fs::read_to_string(path)?,
            "WEBVTT\n\n1\n00:00:00.000 --> 00:00:01.000\nHi\n\n"
        );
        assert!(matches!(
            check_sidecar(&options, &project, sequence_id, &output),
            Err(ExportError::SidecarExists(_))
        ));
        assert!(write_sidecar(&project, sequence_id, &output, &options).is_err());
        // An .srt beside it does not block a .vtt, and the other way round.
        let srt = CaptionExport {
            sidecar: true,
            ..CaptionExport::default()
        };
        check_sidecar(&srt, &project, sequence_id, &output)?;
        assert_eq!(
            CaptionSidecar::for_path(Path::new("a/B.VTT")),
            CaptionSidecar::WebVtt
        );
        assert_eq!(
            CaptionSidecar::for_path(Path::new("b.srt")),
            CaptionSidecar::Srt
        );
        assert_eq!(
            CaptionSidecar::for_path(Path::new("c")),
            CaptionSidecar::Srt
        );
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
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
            legacy_caption_style(CaptionSize::Small, true, TitleAlignment::Center),
        )?;
        let large = caption_layer(
            &caption("Hello"),
            640,
            480,
            legacy_caption_style(CaptionSize::Large, true, TitleAlignment::Center),
        )?;
        assert!(drawn_rows(&large).len() > drawn_rows(&small).len());
        let no_background = caption_layer(
            &caption("Hello there"),
            320,
            180,
            CaptionStyle {
                background: None,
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

    #[test]
    fn placement_outline_and_shadow_follow_the_style() -> Result<(), ExportError> {
        let text = caption("Placed");
        let rows = |placement| -> Result<(usize, usize), ExportError> {
            let frame = caption_layer(
                &text,
                320,
                180,
                CaptionStyle {
                    placement,
                    ..CaptionStyle::default()
                },
            )?;
            let drawn = drawn_rows(&frame);
            Ok((
                drawn
                    .first()
                    .copied()
                    .ok_or(ExportError::InvalidVideoSettings)?,
                drawn
                    .last()
                    .copied()
                    .ok_or(ExportError::InvalidVideoSettings)?,
            ))
        };
        let (top_first, top_last) = rows(CaptionPlacement::Top)?;
        let (middle_first, middle_last) = rows(CaptionPlacement::Middle)?;
        let (bottom_first, _) = rows(CaptionPlacement::Bottom)?;
        assert!(
            top_first >= 9 && top_last < 60,
            "top: {top_first}..{top_last}"
        );
        assert!(
            middle_first < 90 && middle_last > 90,
            "middle: {middle_first}..{middle_last}"
        );
        assert!(bottom_first > 120, "bottom: {bottom_first}");
        let plain = CaptionStyle {
            background: None,
            ..CaptionStyle::default()
        };
        let count = |style| -> Result<usize, ExportError> {
            Ok(caption_layer(&text, 320, 180, style)?
                .pixels
                .iter()
                .filter(|pixel| pixel.alpha > 0.0)
                .count())
        };
        let outline = CaptionStyle::PRESETS[2].1;
        assert!(
            count(outline)? > count(plain)?,
            "outline and shadow add pixels"
        );
        let (title, title_style) = caption_overlay(&text, 1080, CaptionStyle::PRESETS[3].1);
        assert!(title_style.all_caps && title.stroke.is_some());
        assert!((title.font_size - 86.4).abs() < 0.01);
        Ok(())
    }
}

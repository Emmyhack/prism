//! `export-sequence`: the complete-sequence export (every visible video
//! track, the full mix) with a named preset, optionally normalised to a
//! loudness target (`docs/QUESTIONS.md`, "CLI export loudness"), in a
//! chosen format (`--format`; "Export formats").

use super::export_commands::{parse_uuid, required};
use super::{CliError, CliOutcome};
use prism_core::SequenceId;
use prism_export::{
    BasicMp4Exporter, ExportFormat, ExportPreset, LoudnessTarget, SequenceExportOptions,
    SequenceMp4ExportRequest,
};
use prism_persistence::load;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Parsed `export-sequence` command.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // independent command-line switches
pub struct ExportSequenceArgs {
    /// Project to read.
    pub project: PathBuf,
    /// Sequence to export.
    pub sequence_id: SequenceId,
    /// Named preset.
    pub preset: ExportPreset,
    /// New output path.
    pub output: PathBuf,
    /// What to write (`--format`); H.264 in MP4 when left out.
    pub format: ExportFormat,
    /// Loudness the mix is normalised to; None leaves it as mixed.
    pub loudness: Option<LoudnessTarget>,
    /// Write a loudness report beside the output (`--loudness-report`).
    pub loudness_report: bool,
    /// Limit true peaks to reach the target (`--limit`).
    pub limiter: bool,
    /// Composite the picture on the GPU (`--render-on-gpu`; `docs/QUESTIONS.md`,
    /// "Render on GPU by default (#554)"); off unless given.
    pub render_on_gpu: bool,
    /// Keep transparency (`--alpha`; `docs/QUESTIONS.md`, "Transparency in
    /// `ProRes` 4444 exports (#648)"); `ProRes` 4444 and 4444 XQ only.
    pub alpha: bool,
    /// Stems beside the output (`--stems tracks|submixes`;
    /// `docs/QUESTIONS.md`, "Audio stems (#674)"); none unless given.
    pub stems: prism_export::StemSet,
    /// Carry the stems in the export after the mix (`--stems-in-file`;
    /// `docs/QUESTIONS.md`, "Stems inside the export (#676)").
    pub stems_in_file: bool,
    /// Captions: `--burn-captions`, `--caption-file srt|vtt`,
    /// `--embed-captions` and `--caption-tracks 0,2` (`docs/QUESTIONS.md`,
    /// "Captions on scripted exports" and "Caption tracks on export").
    pub captions: prism_export::CaptionExport,
    /// Encoder executable.
    pub ffmpeg: PathBuf,
    /// Validation-probe executable.
    pub ffprobe: PathBuf,
}

#[derive(Default)]
struct Values {
    project: Option<OsString>,
    sequence: Option<OsString>,
    preset: Option<OsString>,
    format: Option<OsString>,
    output: Option<OsString>,
    loudness: Option<OsString>,
    stems: Option<OsString>,
    true_peak: Option<OsString>,
    caption_file: Option<OsString>,
    caption_tracks: Option<OsString>,
    ffmpeg: Option<OsString>,
    ffprobe: Option<OsString>,
}

fn text(value: OsString, option: &'static str) -> Result<String, CliError> {
    value
        .into_string()
        .map_err(|_| CliError::NonUtf8Value(option))
}

fn number(value: &str, option: &'static str) -> Result<f32, CliError> {
    value
        .parse::<f32>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| CliError::InvalidValue {
            option,
            value: value.to_owned(),
        })
}

/// `--loudness web|broadcast|<LUFS>` and `--true-peak <dBTP>` as a target.
pub(super) fn loudness(
    loudness: Option<OsString>,
    true_peak: Option<OsString>,
) -> Result<Option<LoudnessTarget>, CliError> {
    let Some(loudness) = loudness else {
        return match true_peak {
            Some(_) => Err(CliError::MissingOption("--loudness")),
            None => Ok(None),
        };
    };
    let loudness = text(loudness, "--loudness")?;
    let mut target = match loudness.as_str() {
        "web" => LoudnessTarget::WEB,
        "broadcast" => LoudnessTarget::BROADCAST,
        lufs => LoudnessTarget {
            lufs: number(lufs, "--loudness")?,
            ..LoudnessTarget::WEB
        },
    };
    if let Some(true_peak) = true_peak {
        let true_peak = text(true_peak, "--true-peak")?;
        target.true_peak_ceiling_dbtp = number(&true_peak, "--true-peak")?;
        if !target.is_valid() {
            return Err(CliError::InvalidValue {
                option: "--true-peak",
                value: true_peak,
            });
        }
    }
    if !target.is_valid() {
        return Err(CliError::InvalidValue {
            option: "--loudness",
            value: loudness,
        });
    }
    Ok(Some(target))
}

/// `--caption-file`, `--caption-tracks`, `--burn-captions` and
/// `--embed-captions` as caption options.
fn captions(
    (caption_file, caption_tracks): (Option<OsString>, Option<OsString>),
    burn_captions: bool,
    embed_captions: bool,
) -> Result<prism_export::CaptionExport, CliError> {
    let caption_file = caption_file
        .map(|value| text(value, "--caption-file"))
        .transpose()?;
    if let Some(file) = &caption_file {
        super::recipe_captions::caption_file(file).map_err(|_| CliError::InvalidValue {
            option: "--caption-file",
            value: file.clone(),
        })?;
    }
    let tracks = caption_tracks
        .map(|value| text(value, "--caption-tracks"))
        .transpose()?;
    let bad_tracks = || CliError::InvalidValue {
        option: "--caption-tracks",
        value: tracks.clone().unwrap_or_default(),
    };
    super::recipe_captions::RecipeCaptions {
        burn_in: burn_captions,
        file: caption_file,
        embed: embed_captions,
        tracks: tracks
            .as_deref()
            .map(super::recipe_captions::caption_tracks)
            .transpose()
            .map_err(|_| bad_tracks())?,
    }
    .options()
    .map_err(|_| bad_tracks())
}

/// Parses `export-sequence`.
///
/// # Errors
///
/// Returns [`CliError`] for missing, duplicate, unknown, or malformed
/// options, including a loudness outside -40 to -5 LUFS, a true-peak
/// ceiling outside -12 to 0 dBTP, or `--loudness-report` or `--limit`
/// without `--loudness`, an unknown `--format`, or an `--output` that does
/// not end in the format's extension.
pub fn parse_export_sequence(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<ExportSequenceArgs, CliError> {
    let mut arguments = arguments.into_iter();
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new("export-sequence")) {
        return Err(CliError::Usage);
    }
    let mut values = Values::default();
    let (mut loudness_report, mut limiter) = (false, false);
    let (mut burn_captions, mut embed_captions) = (false, false);
    let (mut render_on_gpu, mut alpha) = (false, false);
    let mut stems_in_file = false;
    while let Some(flag) = arguments.next() {
        let flag = flag.to_str().ok_or(CliError::NonUtf8Value("option"))?;
        // The options without a value.
        let switch = match flag {
            "--loudness-report" => Some(&mut loudness_report),
            "--limit" => Some(&mut limiter),
            "--burn-captions" => Some(&mut burn_captions),
            "--embed-captions" => Some(&mut embed_captions),
            "--render-on-gpu" => Some(&mut render_on_gpu),
            "--alpha" => Some(&mut alpha),
            "--stems-in-file" => Some(&mut stems_in_file),
            _ => None,
        };
        if let Some(switch) = switch {
            if std::mem::replace(switch, true) {
                return Err(CliError::InvalidOption(flag.to_owned()));
            }
            continue;
        }
        let value = arguments
            .next()
            .ok_or(CliError::MissingOption("option value"))?;
        let destination = match flag {
            "--project" => &mut values.project,
            "--sequence" => &mut values.sequence,
            "--preset" => &mut values.preset,
            "--format" => &mut values.format,
            "--output" => &mut values.output,
            "--loudness" => &mut values.loudness,
            "--stems" => &mut values.stems,
            "--true-peak" => &mut values.true_peak,
            "--caption-file" => &mut values.caption_file,
            "--caption-tracks" => &mut values.caption_tracks,
            "--ffmpeg" => &mut values.ffmpeg,
            "--ffprobe" => &mut values.ffprobe,
            _ => return Err(CliError::InvalidOption(flag.to_owned())),
        };
        if destination.replace(value).is_some() {
            return Err(CliError::InvalidOption(flag.to_owned()));
        }
    }
    let preset = text(required(values.preset, "--preset")?, "--preset")?;
    let captions = captions(
        (values.caption_file.take(), values.caption_tracks.take()),
        burn_captions,
        embed_captions,
    )?;
    let loudness = loudness(values.loudness, values.true_peak)?;
    if (loudness_report || limiter) && loudness.is_none() {
        return Err(CliError::MissingOption("--loudness"));
    }
    let output = PathBuf::from(required(values.output, "--output")?);
    let format = values
        .format
        .map(|value| checked_format(&text(value, "--format")?, &output))
        .transpose()?
        .unwrap_or_default();
    if alpha && !prism_export::supports_alpha(format) {
        return Err(CliError::InvalidValue {
            option: "--alpha",
            value: "only --format prores-4444 and prores-4444xq keep transparency".to_owned(),
        });
    }
    let stems = stem_set(values.stems.take(), (stems_in_file, format))?;
    Ok(ExportSequenceArgs {
        stems,
        stems_in_file,
        project: PathBuf::from(required(values.project, "--project")?),
        sequence_id: SequenceId::from_uuid(parse_uuid(
            required(values.sequence, "--sequence")?,
            "--sequence",
        )?),
        preset: ExportPreset::parse(&preset).map_err(|_| CliError::InvalidValue {
            option: "--preset",
            value: preset,
        })?,
        output,
        format,
        loudness,
        loudness_report,
        limiter,
        render_on_gpu,
        alpha,
        captions,
        ffmpeg: PathBuf::from(required(values.ffmpeg, "--ffmpeg")?),
        ffprobe: PathBuf::from(required(values.ffprobe, "--ffprobe")?),
    })
}

/// The stems `--stems` asks for: `tracks` or `submixes`, none when absent.
/// `--stems-in-file` (`in_file`) needs `--stems` and a format with a
/// picture (#676).
fn stem_set(
    value: Option<OsString>,
    (in_file, format): (bool, ExportFormat),
) -> Result<prism_export::StemSet, CliError> {
    let Some(value) = value.map(|value| text(value, "--stems")).transpose()? else {
        if in_file {
            return Err(CliError::MissingOption("--stems"));
        }
        return Ok(prism_export::StemSet::None);
    };
    if in_file && format.is_audio_only() {
        return Err(CliError::InvalidValue {
            option: "--stems-in-file",
            value: "WAV and MP3 hold one mix; leave it out to write stems as files".to_owned(),
        });
    }
    match value.as_str() {
        "tracks" => Ok(prism_export::StemSet::Tracks),
        "submixes" => Ok(prism_export::StemSet::Submixes),
        _ => Err(CliError::InvalidValue {
            option: "--stems",
            value: format!("{value}: use tracks or submixes"),
        }),
    }
}

/// The format named `value` (see [`ExportFormat::id`]), refused unless
/// `output` ends in its extension, so a `ProRes` export is never written as
/// `.mp4`.
pub(super) fn checked_format(value: &str, output: &Path) -> Result<ExportFormat, CliError> {
    let format = ExportFormat::from_id(value).ok_or_else(|| CliError::InvalidValue {
        option: "--format",
        value: value.to_owned(),
    })?;
    let extension = output.extension().and_then(|extension| extension.to_str());
    if !extension.is_some_and(|extension| extension.eq_ignore_ascii_case(format.extension())) {
        return Err(CliError::InvalidValue {
            option: "--output",
            value: format!(
                "{} (a {} export ends in .{})",
                output.display(),
                format.id(),
                format.extension()
            ),
        });
    }
    Ok(format)
}

pub(super) fn run_export_sequence(arguments: Vec<OsString>) -> Result<CliOutcome, CliError> {
    let parsed = parse_export_sequence(arguments)?;
    let project = load(&parsed.project)?;
    // Software unless PRISM_HWACCEL=auto (`docs/QUESTIONS.md`, "Hardware
    // decoding").
    prism_media::configure_hardware_decode(&parsed.ffmpeg, prism_media::HardwareDecode::Off);
    let export = BasicMp4Exporter::new(&parsed.ffmpeg, &parsed.ffprobe)
        .export_sequence_with_options(
            &project,
            parsed.sequence_id,
            &SequenceMp4ExportRequest::from_preset(parsed.preset, parsed.output),
            &SequenceExportOptions {
                loudness: parsed.loudness,
                loudness_report: parsed.loudness_report,
                limiter: parsed.limiter,
                captions: parsed.captions,
                format: parsed.format,
                render_on_gpu: parsed.render_on_gpu,
                alpha: parsed.alpha,
                stems: parsed.stems,
                stems_in_file: parsed.stems_in_file,
            },
            None,
            |_| {},
        )?;
    Ok(CliOutcome::ExportedSequence(export))
}

/// One line on what normalising did, for the terminal.
#[must_use]
pub fn loudness_summary(report: &prism_export::LoudnessReport) -> String {
    if !report.measured_lufs.is_finite() {
        return "Loudness: the mix is silent; left as it is".to_owned();
    }
    let held = if report.peak_limited {
        " (held by the true-peak ceiling)".to_owned()
    } else if report.limiting_db >= 0.05 {
        format!(" (peaks limited by up to {:.1} dB)", report.limiting_db)
    } else {
        String::new()
    };
    format!(
        "Loudness: measured {:.1} LUFS, true peak {:.1} dBTP, range {:.1} LU; gain {:+.1} dB to {:.1} LUFS{held}",
        report.measured_lufs,
        report.true_peak_dbtp,
        report.loudness_range_lu,
        report.gain_db,
        report.output_lufs()
    )
}

#[cfg(test)]
mod tests {
    use super::parse_export_sequence;
    use crate::CliError;
    use prism_export::LoudnessTarget;
    use std::ffi::OsString;

    fn parse(extra: &[&str]) -> Result<Option<LoudnessTarget>, CliError> {
        parse_all(extra).map(|parsed| parsed.loudness)
    }

    fn parse_all(extra: &[&str]) -> Result<super::ExportSequenceArgs, CliError> {
        let mut arguments: Vec<OsString> = [
            "export-sequence",
            "--project",
            "edit.prism",
            "--sequence",
            "11111111-1111-4111-8111-111111111111",
            "--preset",
            "youtube-1080p",
            "--output",
            "out.mp4",
            "--ffmpeg",
            "ffmpeg",
            "--ffprobe",
            "ffprobe",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        arguments.extend(extra.iter().map(OsString::from));
        parse_export_sequence(arguments)
    }

    #[test]
    fn the_loudness_report_needs_a_target() -> Result<(), CliError> {
        assert!(!parse_all(&["--loudness", "web"])?.loudness_report);
        assert!(parse_all(&["--loudness-report", "--loudness", "web"])?.loudness_report);
        assert!(parse_all(&["--loudness", "-16", "--loudness-report"])?.loudness_report);
        assert!(matches!(
            parse_all(&["--loudness-report"]),
            Err(CliError::MissingOption("--loudness"))
        ));
        assert!(
            parse_all(&[
                "--loudness",
                "web",
                "--loudness-report",
                "--loudness-report"
            ])
            .is_err()
        );
        assert!(!parse_all(&["--loudness", "web"])?.limiter);
        assert!(!parse_all(&[])?.render_on_gpu, "off unless asked");
        assert!(parse_all(&["--render-on-gpu"])?.render_on_gpu);
        assert!(parse_all(&["--render-on-gpu", "--render-on-gpu"]).is_err());
        // Transparency (#648): ProRes 4444 only.
        assert!(!parse_all(&[])?.alpha, "off unless asked");
        assert!(parse_all(&["--alpha"]).is_err(), "not with H.264");
        assert_eq!(parse_all(&[])?.stems, prism_export::StemSet::None);
        assert_eq!(
            parse_all(&["--stems", "submixes"])?.stems,
            prism_export::StemSet::Submixes
        );
        assert!(parse_all(&["--stems", "channels"]).is_err());
        assert!(parse_all(&["--stems", "tracks", "--stems-in-file"])?.stems_in_file);
        assert!(parse_all(&["--stems-in-file"]).is_err(), "needs --stems");
        let prores = |extra: &[&str]| {
            let mut arguments: Vec<OsString> = [
                "export-sequence",
                "--project",
                "edit.prism",
                "--sequence",
                "11111111-1111-4111-8111-111111111111",
                "--preset",
                "youtube-1080p",
                "--output",
                "out.mov",
                "--ffmpeg",
                "ffmpeg",
                "--ffprobe",
                "ffprobe",
            ]
            .into_iter()
            .map(OsString::from)
            .collect();
            arguments.extend(extra.iter().map(OsString::from));
            parse_export_sequence(arguments)
        };
        assert!(prores(&["--format", "prores-4444", "--alpha"])?.alpha);
        assert!(prores(&["--format", "prores-4444xq", "--alpha"])?.alpha);
        assert!(prores(&["--format", "prores-hq", "--alpha"]).is_err());
        assert!(parse_all(&["--limit", "--loudness", "web"])?.limiter);
        assert!(matches!(
            parse_all(&["--limit"]),
            Err(CliError::MissingOption("--loudness"))
        ));
        assert!(parse_all(&["--loudness", "web", "--limit", "--limit"]).is_err());
        Ok(())
    }

    #[test]
    fn caption_options_parse() -> Result<(), CliError> {
        let none = parse_all(&[])?.captions;
        assert!(!none.burn_in && !none.sidecar && !none.embed);
        let all = parse_all(&[
            "--burn-captions",
            "--caption-file",
            "vtt",
            "--embed-captions",
        ])?
        .captions;
        assert!(all.burn_in && all.sidecar && all.embed);
        assert_eq!(all.sidecar_format, prism_export::CaptionSidecar::WebVtt);
        assert!(matches!(
            parse_all(&["--caption-file", "ass"]),
            Err(CliError::InvalidValue {
                option: "--caption-file",
                ..
            })
        ));
        assert!(parse_all(&["--embed-captions", "--embed-captions"]).is_err());
        let some = parse_all(&["--embed-captions", "--caption-tracks", "1,0"])?.captions;
        assert_eq!(some.tracks, Some(vec![1, 0]));
        assert!(parse_all(&[])?.captions.tracks.is_none());
        for refused in ["", "1,1", "a"] {
            assert!(
                matches!(
                    parse_all(&["--caption-tracks", refused]),
                    Err(CliError::InvalidValue {
                        option: "--caption-tracks",
                        ..
                    })
                ),
                "{refused:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn the_format_parses_and_must_match_the_extension() -> Result<(), CliError> {
        assert_eq!(parse_all(&[])?.format, prism_export::ExportFormat::H264Mp4);
        let mut arguments = vec![
            "export-sequence",
            "--project",
            "edit.prism",
            "--sequence",
            "11111111-1111-4111-8111-111111111111",
            "--preset",
            "youtube-1080p",
            "--ffmpeg",
            "ffmpeg",
            "--ffprobe",
            "ffprobe",
            "--format",
            "ProRes-HQ",
            "--output",
        ];
        let parse_output = |arguments: &[&str], output: &str| {
            let mut arguments: Vec<OsString> =
                arguments.iter().copied().map(OsString::from).collect();
            arguments.push(OsString::from(output));
            parse_export_sequence(arguments)
        };
        assert_eq!(
            parse_output(&arguments, "film.MOV")?.format,
            prism_export::ExportFormat::ProRes(prism_export::ProResFlavour::Hq)
        );
        assert!(matches!(
            parse_output(&arguments, "film.mp4"),
            Err(CliError::InvalidValue {
                option: "--output",
                ..
            })
        ));
        arguments[12] = "avi";
        assert!(matches!(
            parse_output(&arguments, "film.avi"),
            Err(CliError::InvalidValue {
                option: "--format",
                ..
            })
        ));
        Ok(())
    }

    #[test]
    fn loudness_options_parse_and_validate() -> Result<(), CliError> {
        assert_eq!(parse(&[])?, None);
        assert_eq!(parse(&["--loudness", "web"])?, Some(LoudnessTarget::WEB));
        assert_eq!(
            parse(&["--loudness", "broadcast"])?,
            Some(LoudnessTarget::BROADCAST)
        );
        assert_eq!(
            parse(&["--loudness", "-16", "--true-peak", "-2"])?,
            Some(LoudnessTarget {
                lufs: -16.0,
                true_peak_ceiling_dbtp: -2.0
            })
        );
        for bad in [
            &["--loudness", "loud"][..],
            &["--loudness", "-2"],
            &["--loudness", "NaN"],
            &["--loudness", "web", "--true-peak", "1"],
            &["--true-peak", "-1"],
            &["--loudness", "web", "--loudness", "web"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        Ok(())
    }
}

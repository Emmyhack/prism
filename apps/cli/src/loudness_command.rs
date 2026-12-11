//! `measure-loudness`: measures a sequence's full mix without exporting it
//! (`docs/QUESTIONS.md`, "CLI loudness measurement").

use super::export_commands::{parse_uuid, required};
use super::sequence_export_command::loudness;
use super::{CliError, CliOutcome};
use prism_core::SequenceId;
use prism_export::{LoudnessReport, LoudnessTarget, measure_sequence_loudness};
use prism_persistence::load;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;

/// Parsed `measure-loudness` command.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasureLoudnessArgs {
    /// Project to read.
    pub project: PathBuf,
    /// Sequence to measure.
    pub sequence_id: SequenceId,
    /// Target to work out a gain for; None only measures.
    pub loudness: Option<LoudnessTarget>,
    /// Let a true-peak limiter reach the target (`--limit`).
    pub limiter: bool,
    /// Decoder executable.
    pub ffmpeg: PathBuf,
    /// Probe executable.
    pub ffprobe: PathBuf,
}

/// Parses `measure-loudness`.
///
/// # Errors
///
/// Returns [`CliError`] for missing, duplicate, unknown or malformed
/// options, a target outside -40 to -5 LUFS or a ceiling outside -12 to
/// 0 dBTP, or `--limit` or `--true-peak` without `--loudness`.
pub fn parse_measure_loudness(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<MeasureLoudnessArgs, CliError> {
    let mut arguments = arguments.into_iter();
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new("measure-loudness")) {
        return Err(CliError::Usage);
    }
    let mut values: [Option<OsString>; 6] = Default::default();
    let mut limiter = false;
    while let Some(flag) = arguments.next() {
        let flag = flag.to_str().ok_or(CliError::NonUtf8Value("option"))?;
        if flag == "--limit" {
            if std::mem::replace(&mut limiter, true) {
                return Err(CliError::InvalidOption(flag.to_owned()));
            }
            continue;
        }
        let slot = match flag {
            "--project" => 0,
            "--sequence" => 1,
            "--loudness" => 2,
            "--true-peak" => 3,
            "--ffmpeg" => 4,
            "--ffprobe" => 5,
            _ => return Err(CliError::InvalidOption(flag.to_owned())),
        };
        let value = arguments
            .next()
            .ok_or(CliError::MissingOption("option value"))?;
        if values[slot].replace(value).is_some() {
            return Err(CliError::InvalidOption(flag.to_owned()));
        }
    }
    let [project, sequence, target, true_peak, ffmpeg, ffprobe] = values;
    let loudness = loudness(target, true_peak)?;
    if limiter && loudness.is_none() {
        return Err(CliError::MissingOption("--loudness"));
    }
    Ok(MeasureLoudnessArgs {
        project: PathBuf::from(required(project, "--project")?),
        sequence_id: SequenceId::from_uuid(parse_uuid(
            required(sequence, "--sequence")?,
            "--sequence",
        )?),
        loudness,
        limiter,
        ffmpeg: PathBuf::from(required(ffmpeg, "--ffmpeg")?),
        ffprobe: PathBuf::from(required(ffprobe, "--ffprobe")?),
    })
}

pub(super) fn run_measure_loudness(arguments: Vec<OsString>) -> Result<CliOutcome, CliError> {
    let parsed = parse_measure_loudness(arguments)?;
    let project = load(&parsed.project)?;
    let report = measure_sequence_loudness(
        (&parsed.ffmpeg, &parsed.ffprobe),
        &project,
        parsed.sequence_id,
        parsed.loudness.unwrap_or(LoudnessTarget::WEB),
        parsed.limiter,
        None,
    )?;
    Ok(CliOutcome::Information(measurement_text(
        report.as_ref(),
        parsed.loudness,
    )))
}

/// What `measure-loudness` prints: the measurement, then with a target the
/// gain an export normalised to it would apply.
#[must_use]
pub fn measurement_text(report: Option<&LoudnessReport>, target: Option<LoudnessTarget>) -> String {
    let Some(report) = report.filter(|report| report.measured_lufs.is_finite()) else {
        return "Loudness: the mix is silent".to_owned();
    };
    let mut text = format!(
        "Loudness: {:.1} LUFS integrated, true peak {:.1} dBTP, range {:.1} LU",
        report.measured_lufs, report.true_peak_dbtp, report.loudness_range_lu
    );
    if let Some(target) = target {
        let held = if report.peak_limited {
            "; the true-peak ceiling holds it back"
        } else if report.limiting_db >= 0.05 {
            "; the limiter turns peaks down"
        } else {
            ""
        };
        let _ = write!(
            text,
            "\nTo reach {:.1} LUFS (ceiling {:.1} dBTP): gain {:+.1} dB to {:.1} LUFS{held}",
            target.lufs,
            target.true_peak_ceiling_dbtp,
            report.gain_db,
            report.output_lufs(),
        );
        if report.limiting_db >= 0.05 {
            let _ = write!(text, " by up to {:.1} dB", report.limiting_db);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{measurement_text, parse_measure_loudness};
    use crate::CliError;
    use prism_export::{LoudnessReport, LoudnessTarget};
    use std::ffi::OsString;

    fn parse(extra: &[&str]) -> Result<super::MeasureLoudnessArgs, CliError> {
        let mut arguments: Vec<OsString> = [
            "measure-loudness",
            "--project",
            "edit.prism",
            "--sequence",
            "11111111-1111-4111-8111-111111111111",
            "--ffmpeg",
            "ffmpeg",
            "--ffprobe",
            "ffprobe",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        arguments.extend(extra.iter().map(OsString::from));
        parse_measure_loudness(arguments)
    }

    #[test]
    fn options_parse_and_validate() -> Result<(), CliError> {
        let plain = parse(&[])?;
        assert_eq!((plain.loudness, plain.limiter), (None, false));
        let web = parse(&["--loudness", "web", "--limit"])?;
        assert_eq!(
            (web.loudness, web.limiter),
            (Some(LoudnessTarget::WEB), true)
        );
        for bad in [
            &["--limit"][..],
            &["--true-peak", "-1"],
            &["--loudness", "-2"],
            &["--loudness", "web", "--limit", "--limit"],
            &["--project", "again.prism"],
            &["--output", "out.mp4"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        Ok(())
    }

    #[test]
    fn the_text_reports_the_measurement_and_the_gain() {
        let report = LoudnessReport {
            measured_lufs: -20.04,
            true_peak_dbtp: -3.0,
            gain_db: 4.0,
            peak_limited: false,
            loudness_range_lu: 5.5,
            limiting_db: 0.0,
            limiter_loss_lu: 0.0,
        };
        assert_eq!(
            measurement_text(Some(&report), None),
            "Loudness: -20.0 LUFS integrated, true peak -3.0 dBTP, range 5.5 LU"
        );
        let held = LoudnessReport {
            gain_db: 2.0,
            peak_limited: true,
            ..report
        };
        assert_eq!(
            measurement_text(Some(&held), Some(LoudnessTarget::WEB))
                .lines()
                .nth(1),
            Some(
                "To reach -14.0 LUFS (ceiling -1.0 dBTP): gain +2.0 dB to -18.0 LUFS; \
                 the true-peak ceiling holds it back"
            )
        );
        assert_eq!(measurement_text(None, None), "Loudness: the mix is silent");
    }
}

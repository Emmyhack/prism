//! Loudness normalisation on export (`docs/QUESTIONS.md`, "Loudness
//! matching"): the rendered mix is measured to EBU R128 and turned up or
//! down as a whole to reach a target, never so far that its true peak
//! (BS.1770, between samples) passes the ceiling.

use super::mix_export::{MixAudioFile, render_blocks};
use super::{
    BasicMp4Exporter, CaptionExport, ExportCancellation, ExportError, ExportReport,
    SequenceMp4ExportRequest,
};
use prism_audio::LoudnessMeter;
use prism_core::SequenceId;
use prism_project::Project;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Samples read and written at a time while measuring or scaling the mix.
const BUFFER_SAMPLES: usize = 1 << 16;

/// The loudness an export is normalised to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessTarget {
    /// Integrated loudness to reach, -40 to -5 LUFS.
    pub lufs: f32,
    /// Highest true peak allowed after the gain, -12 to 0 dBTP. True peak
    /// rather than sample peak, so the ceiling holds through AAC encoding.
    pub true_peak_ceiling_dbtp: f32,
}

impl LoudnessTarget {
    /// Streaming and podcast platforms: -14 LUFS, true peaks at -1 dBTP.
    pub const WEB: Self = Self {
        lufs: -14.0,
        true_peak_ceiling_dbtp: -1.0,
    };
    /// EBU R128 broadcast: -23 LUFS, true peaks at -1 dBTP.
    pub const BROADCAST: Self = Self {
        lufs: -23.0,
        true_peak_ceiling_dbtp: -1.0,
    };

    /// Whether both values are finite and in range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        (-40.0..=-5.0).contains(&self.lufs) && (-12.0..=0.0).contains(&self.true_peak_ceiling_dbtp)
    }
}

/// How loud a mix measured, and the gain normalising applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessReport {
    /// Integrated loudness before the gain; negative infinity for silence.
    pub measured_lufs: f64,
    /// True peak before the gain in dBTP; negative infinity for silence.
    pub true_peak_dbtp: f32,
    /// Gain applied to the whole mix in dB.
    pub gain_db: f32,
    /// Whether the peak ceiling held the gain below what the target needed.
    pub peak_limited: bool,
    /// Loudness range in LU (EBU Tech 3342); the gain does not change it.
    pub loudness_range_lu: f64,
}

impl LoudnessReport {
    /// The report for what `meter` measured: the gain that reaches
    /// `target` without passing its ceiling.
    fn measured(meter: &LoudnessMeter, target: LoudnessTarget) -> Self {
        Self::plan(
            meter.integrated().lufs,
            meter.true_peak(),
            meter.loudness_range(),
            target,
        )
    }

    /// The report for a mix measuring `lufs` with true peak `peak`
    /// (linear) and loudness range `loudness_range_lu`.
    #[allow(clippy::cast_possible_truncation)]
    fn plan(lufs: f64, peak: f32, loudness_range_lu: f64, target: LoudnessTarget) -> Self {
        let true_peak_dbtp = if peak > 0.0 {
            20.0 * peak.log10()
        } else {
            f32::NEG_INFINITY
        };
        if !lufs.is_finite() {
            return Self {
                measured_lufs: lufs,
                true_peak_dbtp,
                gain_db: 0.0,
                peak_limited: false,
                loudness_range_lu,
            };
        }
        let wanted = (f64::from(target.lufs) - lufs) as f32;
        let room = target.true_peak_ceiling_dbtp - true_peak_dbtp;
        Self {
            measured_lufs: lufs,
            true_peak_dbtp,
            gain_db: wanted.min(room),
            peak_limited: wanted > room,
            loudness_range_lu,
        }
    }

    /// Loudness after the gain.
    #[must_use]
    pub fn output_lufs(self) -> f64 {
        self.measured_lufs + f64::from(self.gain_db)
    }
}

/// Options for [`BasicMp4Exporter::export_sequence_with_options`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SequenceExportOptions {
    /// How the sequence's captions are carried.
    pub captions: CaptionExport,
    /// Loudness to normalise the mix to; None leaves it as mixed.
    pub loudness: Option<LoudnessTarget>,
    /// Write a loudness report beside the output (see
    /// [`loudness_report_path`]) when the mix is normalised.
    pub loudness_report: bool,
}

/// A finished sequence export.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceExport {
    /// What the output was checked to contain.
    pub report: ExportReport,
    /// The normalisation, when one was asked for and the mix has audio.
    pub loudness: Option<LoudnessReport>,
    /// Where the loudness report was written, when one was.
    pub loudness_report: Option<PathBuf>,
}

/// Where the loudness report for `output` goes: the same name with
/// `.loudness.txt`.
#[must_use]
pub fn loudness_report_path(output: &Path) -> PathBuf {
    output.with_extension("loudness.txt")
}

/// The report's text: the target, what the mix measured, the gain and the
/// result. `file` names the export it describes.
#[must_use]
pub fn loudness_report_text(file: &str, target: LoudnessTarget, report: LoudnessReport) -> String {
    let measured = if report.measured_lufs.is_finite() {
        format!(
            "{:.1} LUFS integrated, true peak {:.1} dBTP, loudness range {:.1} LU",
            report.measured_lufs, report.true_peak_dbtp, report.loudness_range_lu
        )
    } else {
        "silent".to_owned()
    };
    let result = if report.measured_lufs.is_finite() {
        format!(
            "{:.1} LUFS integrated, true peak {:.1} dBTP",
            report.output_lufs(),
            report.true_peak_dbtp + report.gain_db
        )
    } else {
        "silent; left as it is".to_owned()
    };
    let held = if report.peak_limited {
        format!(
            "Note: the {:.1} dBTP true-peak ceiling held the gain back; the target needed more.\n",
            target.true_peak_ceiling_dbtp
        )
    } else {
        String::new()
    };
    format!(
        "Loudness report\n\
         File: {file}\n\
         Target: {:.1} LUFS integrated, true-peak ceiling {:.1} dBTP\n\
         Measured: {measured}\n\
         Gain applied: {:+.1} dB\n\
         Result: {result}\n\
         {held}\
         Measured to ITU-R BS.1770 / EBU R128 (true peak 4x oversampled, loudness range EBU Tech 3342) on the mix before encoding.\n",
        target.lufs, target.true_peak_ceiling_dbtp, report.gain_db
    )
}

/// Refuses an export whose loudness report would replace a file; called
/// before any work starts.
pub(super) fn check_report(
    options: SequenceExportOptions,
    output: &Path,
) -> Result<(), ExportError> {
    let path = loudness_report_path(output);
    if options.loudness_report && options.loudness.is_some() && path.exists() {
        return Err(ExportError::SidecarExists(path));
    }
    Ok(())
}

/// Writes the report after the export is in place, when one was asked for
/// and the mix was normalised; never replaces a file.
pub(super) fn write_report(
    options: SequenceExportOptions,
    report: Option<LoudnessReport>,
    output: &Path,
) -> Result<Option<PathBuf>, ExportError> {
    let (true, Some(target), Some(report)) = (options.loudness_report, options.loudness, report)
    else {
        return Ok(None);
    };
    let path = loudness_report_path(output);
    let file = output
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let mut handle = std::fs::OpenOptions::new()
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
    handle
        .write_all(loudness_report_text(&file, target, report).as_bytes())
        .map_err(ExportError::Io)?;
    Ok(Some(path))
}

impl MixAudioFile {
    /// Measures the rendered mix and scales it in place to `target`.
    pub(super) fn normalise(&self, target: LoudnessTarget) -> Result<LoudnessReport, ExportError> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.path())?;
        let mut meter = LoudnessMeter::default();
        let mut bytes = vec![0_u8; BUFFER_SAMPLES * 4];
        let mut samples = Vec::with_capacity(BUFFER_SAMPLES);
        loop {
            let read = read_samples(&mut file, &mut bytes, &mut samples)?;
            if read == 0 {
                break;
            }
            meter
                .push(&samples)
                .map_err(|error| ExportError::AudioDecode(error.to_string()))?;
        }
        let report = LoudnessReport::measured(&meter, target);
        if report.gain_db.abs() < 0.001 {
            return Ok(report);
        }
        let gain = 10.0_f32.powf(report.gain_db / 20.0);
        file.seek(SeekFrom::Start(0))?;
        let mut at = 0_u64;
        loop {
            let read = read_samples(&mut file, &mut bytes, &mut samples)?;
            if read == 0 {
                break;
            }
            for (sample, out) in samples.iter().zip(bytes.chunks_exact_mut(4)) {
                out.copy_from_slice(&(sample * gain).to_le_bytes());
            }
            file.seek(SeekFrom::Start(at))?;
            file.write_all(&bytes[..read])?;
            at += u64::try_from(read).map_err(|_| ExportError::InvalidRange)?;
        }
        file.flush()?;
        Ok(report)
    }
}

/// Fills `samples` from the next bytes of `file`; returns the bytes read,
/// a whole number of samples, or 0 at the end.
fn read_samples(
    file: &mut std::fs::File,
    bytes: &mut [u8],
    samples: &mut Vec<f32>,
) -> Result<usize, ExportError> {
    let mut filled = 0;
    while filled < bytes.len() {
        let read = file.read(&mut bytes[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    let whole = filled - filled % 4;
    samples.clear();
    samples.extend(
        bytes[..whole]
            .chunks_exact(4)
            .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]])),
    );
    Ok(whole)
}

/// Measures what a sequence export would encode: its integrated loudness and
/// true peak, or None when no audible track has clips.
///
/// # Errors
///
/// Returns [`ExportError`] for a missing sequence, unreadable media, decode
/// failure or cancellation.
pub fn measure_sequence_loudness(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    target: LoudnessTarget,
    cancellation: Option<&ExportCancellation>,
) -> Result<Option<LoudnessReport>, ExportError> {
    let duration = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?
        .duration()?;
    let mut meter = LoudnessMeter::default();
    let audible = render_blocks(
        tools,
        project,
        sequence_id,
        duration,
        cancellation,
        |block| {
            meter
                .push(block)
                .map_err(|error| ExportError::AudioDecode(error.to_string()))
        },
    )?;
    Ok(audible.then(|| LoudnessReport::measured(&meter, target)))
}

impl BasicMp4Exporter {
    /// Complete sequence export with cancellation and monotonic stage progress.
    ///
    /// Progress reports planning (0), validated inputs (10), encoded output
    /// (90), and finalized output (100). Encoder-level progress remains a future
    /// refinement; values never move backwards.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::export_sequence`].
    pub fn export_sequence_with_control<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<ExportReport, ExportError>
    where
        F: Fn(u8),
    {
        self.export_sequence_with_captions(
            project,
            sequence_id,
            request,
            CaptionExport::default(),
            cancellation,
            progress,
        )
    }

    /// Complete sequence export that also burns in the sequence's captions
    /// and/or writes them beside the video as an `.srt` (see
    /// [`super::sidecar_path`]).
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::export_sequence`], plus
    /// [`ExportError::SidecarExists`] before any work when the sidecar would
    /// replace a file.
    pub fn export_sequence_with_captions<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
        captions: CaptionExport,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<ExportReport, ExportError>
    where
        F: Fn(u8),
    {
        let options = SequenceExportOptions {
            captions,
            ..SequenceExportOptions::default()
        };
        self.export_sequence_with_options(
            project,
            sequence_id,
            request,
            options,
            cancellation,
            progress,
        )
        .map(|export| export.report)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LoudnessReport, LoudnessTarget, SequenceExportOptions, check_report, loudness_report_path,
        loudness_report_text, write_report,
    };

    #[test]
    fn the_report_states_target_measurement_gain_and_result() {
        let quiet = LoudnessReport::plan(-24.0, 0.25, 4.0, LoudnessTarget::WEB);
        assert_eq!(
            loudness_report_text("Episode.mp4", LoudnessTarget::WEB, quiet),
            "Loudness report\n\
             File: Episode.mp4\n\
             Target: -14.0 LUFS integrated, true-peak ceiling -1.0 dBTP\n\
             Measured: -24.0 LUFS integrated, true peak -12.0 dBTP, loudness range 4.0 LU\n\
             Gain applied: +10.0 dB\n\
             Result: -14.0 LUFS integrated, true peak -2.0 dBTP\n\
             Measured to ITU-R BS.1770 / EBU R128 (true peak 4x oversampled, loudness range \
             EBU Tech 3342) on the mix before encoding.\n"
        );
        let peaky = LoudnessReport::plan(-24.0, 0.5, 0.0, LoudnessTarget::WEB);
        let text = loudness_report_text("a.mp4", LoudnessTarget::WEB, peaky);
        assert!(text.contains("Gain applied: +5.0 dB\n"), "{text}");
        assert!(text.contains("Result: -19.0 LUFS integrated, true peak -1.0 dBTP\n"));
        assert!(text.contains("Note: the -1.0 dBTP true-peak ceiling held the gain back"));
        let silent = LoudnessReport::plan(f64::NEG_INFINITY, 0.0, 0.0, LoudnessTarget::BROADCAST);
        let text = loudness_report_text("a.mp4", LoudnessTarget::BROADCAST, silent);
        assert!(
            text.contains(
                "Measured: silent\nGain applied: +0.0 dB\nResult: silent; left as it is\n"
            )
        );
    }

    #[test]
    fn the_report_goes_beside_the_output_and_never_replaces_a_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!(
            "prism-loudness-report-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir_all(&folder)?;
        let output = folder.join("Episode.mp4");
        let path = loudness_report_path(&output);
        assert_eq!(path, folder.join("Episode.loudness.txt"));
        let report = LoudnessReport::plan(-24.0, 0.25, 4.0, LoudnessTarget::WEB);
        let asked = SequenceExportOptions {
            loudness: Some(LoudnessTarget::WEB),
            loudness_report: true,
            ..SequenceExportOptions::default()
        };
        // Not asked for, no target, or no audio: nothing is written.
        for (options, report) in [
            (SequenceExportOptions::default(), Some(report)),
            (
                SequenceExportOptions {
                    loudness: None,
                    ..asked
                },
                Some(report),
            ),
            (asked, None),
        ] {
            assert_eq!(write_report(options, report, &output)?, None);
        }
        assert!(!path.exists());
        check_report(asked, &output)?;
        assert_eq!(
            write_report(asked, Some(report), &output)?,
            Some(path.clone())
        );
        assert!(std::fs::read_to_string(&path)?.contains("File: Episode.mp4\n"));
        // A second export to the same name is refused up front.
        assert!(check_report(asked, &output).is_err());
        assert!(write_report(asked, Some(report), &output).is_err());
        assert!(check_report(SequenceExportOptions::default(), &output).is_ok());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn the_gain_reaches_the_target_unless_the_ceiling_stops_it() {
        let quiet = LoudnessReport::plan(-24.0, 0.25, 4.0, LoudnessTarget::WEB);
        assert!((quiet.gain_db - 10.0).abs() < 1e-4);
        assert!(!quiet.peak_limited);
        assert!((quiet.output_lufs() + 14.0).abs() < 1e-4);
        assert!((quiet.loudness_range_lu - 4.0).abs() < f64::EPSILON);
        // A -6 dBFS peak leaves only 5 dB of room under -1 dBFS.
        let peaky = LoudnessReport::plan(-24.0, 0.5, 0.0, LoudnessTarget::WEB);
        assert!((peaky.gain_db - (-1.0 - 20.0 * 0.5_f32.log10())).abs() < 1e-4);
        assert!(peaky.peak_limited);
        let loud = LoudnessReport::plan(-10.0, 0.9, 0.0, LoudnessTarget::BROADCAST);
        assert!((loud.gain_db + 13.0).abs() < 1e-4);
        let silent = LoudnessReport::plan(f64::NEG_INFINITY, 0.0, 0.0, LoudnessTarget::WEB);
        assert!(silent.gain_db.abs() < f32::EPSILON);
        assert!(
            !LoudnessTarget {
                lufs: -2.0,
                ..LoudnessTarget::WEB
            }
            .is_valid()
        );
    }
}

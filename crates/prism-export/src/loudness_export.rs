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
use std::path::Path;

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
}

/// A finished sequence export.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceExport {
    /// What the output was checked to contain.
    pub report: ExportReport,
    /// The normalisation, when one was asked for and the mix has audio.
    pub loudness: Option<LoudnessReport>,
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
            loudness: None,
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
    use super::{LoudnessReport, LoudnessTarget};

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

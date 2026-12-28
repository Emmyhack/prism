//! Audio-only sequence exports (`docs/QUESTIONS.md`, "Export formats"): the
//! sequence mix, rendered and normalised exactly as a video export's sound,
//! encoded alone to WAV or MP3. Captions go only to caption files.

use super::mix_export::MixAudioFile;
use super::{
    BasicMp4Exporter, ExportCancellation, ExportError, ExportReport, SequenceExport,
    SequenceExportOptions, SequenceMp4ExportRequest, TemporaryExport, run_encoder,
    temporary_output_path,
};
use prism_audio::MIX_SAMPLE_RATE;
use prism_core::SequenceId;
use prism_media::{FfprobeInspector, StreamKind};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

impl BasicMp4Exporter {
    /// Encodes the mix of `sequence_id` over `duration` alone, in
    /// `options.format` (WAV or MP3).
    pub(super) fn export_sequence_audio<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        (request, options): (&SequenceMp4ExportRequest, &SequenceExportOptions),
        duration: RationalTime,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<SequenceExport, ExportError>
    where
        F: Fn(u8),
    {
        progress(10);
        let guard = TemporaryExport::new(temporary_output_path(&request.output)?);
        let mix = MixAudioFile::render(
            (&self.ffmpeg, &self.ffprobe),
            project,
            sequence_id,
            duration,
            guard.path(),
            cancellation,
        )?
        .ok_or(ExportError::NoAudio)?;
        let loudness = match options.loudness {
            Some(target) => Some(mix.normalise(target, options.limiter)?),
            None => None,
        };
        progress(60);
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments(
            mix.path(),
            options.format.audio_arguments(request.audio_bitrate_kbps),
            options.format.container_arguments(),
            guard.path(),
        ));
        let output = run_encoder(command, cancellation)?;
        if !output.status.success() {
            return Err(ExportError::Encoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        progress(90);
        let report = validate(&self.ffprobe, guard.path(), &request.output)?;
        guard.finalize(&request.output)?;
        if options.captions.sidecar {
            super::captions::write_sidecar(
                project,
                sequence_id,
                &request.output,
                &options.captions,
            )?;
        }
        let loudness_report =
            super::loudness_export::write_report(options, loudness, &request.output)?;
        drop(mix);
        let stems = super::stems::write(
            (&self.ffmpeg, &self.ffprobe),
            project,
            (sequence_id, duration),
            (&request.output, options.stems),
            cancellation,
        )?;
        progress(100);
        Ok(SequenceExport {
            report,
            loudness,
            loudness_report,
            picture: super::PictureRenderer::Ffmpeg,
            stems,
            embedded_stems: Vec::new(),
        })
    }
}

/// The encode arguments: the raw mix in, `audio` and `container` out.
fn arguments(
    mix: &Path,
    audio: Vec<String>,
    container: Vec<String>,
    output: &Path,
) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = [
        "-v",
        "error",
        "-f",
        "f32le",
        "-ar",
        &MIX_SAMPLE_RATE.to_string(),
        "-ch_layout",
        "stereo",
        "-i",
    ]
    .map(OsString::from)
    .to_vec();
    arguments.push(mix.as_os_str().to_owned());
    arguments.extend(audio.into_iter().map(OsString::from));
    arguments.extend(container.into_iter().map(OsString::from));
    arguments.push(OsString::from("-y"));
    arguments.push(output.as_os_str().to_owned());
    arguments
}

/// Checks the encoded file has sound, no picture and a positive duration.
fn validate(
    ffprobe: &Path,
    temporary: &Path,
    final_output: &Path,
) -> Result<ExportReport, ExportError> {
    let metadata = FfprobeInspector::new(ffprobe).inspect(temporary)?;
    let byte_length = std::fs::metadata(temporary)?.len();
    if byte_length == 0 {
        return Err(ExportError::InvalidOutput("file is empty"));
    }
    let duration = metadata
        .duration
        .filter(|duration| duration.is_positive())
        .ok_or(ExportError::InvalidOutput("duration is not positive"))?;
    let has_audio = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
    if !has_audio {
        return Err(ExportError::InvalidOutput("audio stream is missing"));
    }
    Ok(ExportReport {
        output: final_output.to_path_buf(),
        byte_length,
        duration,
        has_video: false,
        has_audio,
    })
}

#[cfg(test)]
mod tests {
    use super::arguments;
    use crate::ExportFormat;
    use std::path::Path;

    #[test]
    fn encodes_the_raw_mix_alone() {
        let format = ExportFormat::Mp3;
        let joined = arguments(
            Path::new("m.f32"),
            format.audio_arguments(192),
            format.container_arguments(),
            Path::new("o.mp3"),
        )
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
        assert_eq!(
            joined,
            "-v error -f f32le -ar 48000 -ch_layout stereo -i m.f32 -c:a libmp3lame -b:a 320k -f mp3 -y o.mp3"
        );
    }
}

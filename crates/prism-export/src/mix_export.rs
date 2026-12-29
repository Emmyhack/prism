//! Export audio through the shared mix renderer (Task 8 contract item 6).
//!
//! The whole sequence mix is rendered by [`prism_audio::render_mix`] from
//! the same decoded chunks playback uses, into a temporary raw 48 kHz
//! stereo `f32` file next to the temporary output. The encoder only encodes
//! that file; it no longer mixes.

use super::{ExportCancellation, ExportError};
use prism_audio::{MIX_SAMPLE_RATE, MixScratch, render_mix};
use prism_core::{MediaAssetId, SequenceId};
use prism_media::{
    FfmpegReferenceDecoder, FfprobeInspector, MediaProcessControl, StreamKind,
    fingerprint_with_control,
};
use prism_playback::{
    AudioChunkCache, AudioChunkDecoder, AudioChunkRequest, AudioSource, AudioSourceKey,
    CHUNK_FRAMES, CachedMixSource, FfmpegChunkDecoder, audible_tracks, build_mix_plan,
    plan_mix_chunks,
};
use prism_project::Project;
use prism_timeline::{RationalTime, RoundingMode};
use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Decoded chunks kept while exporting; the renderer moves forward, so a
/// few seconds per source suffice.
const EXPORT_CACHE_BYTES: usize = 64 << 20;

/// Deadline for fingerprinting, inspecting or decoding one chunk.
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);

/// The rendered mix file, removed when dropped.
pub(super) struct MixAudioFile {
    path: PathBuf,
}

impl MixAudioFile {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Renders the audible mix of `sequence_id` over `duration` into a
    /// file beside `temporary_output`. Returns `None` when no audible track
    /// has clips.
    pub(super) fn render(
        tools: (&Path, &Path),
        project: &Project,
        sequence_id: SequenceId,
        duration: RationalTime,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Option<Self>, ExportError> {
        let file = Self {
            path: temporary_output.with_extension("mix.f32"),
        };
        let mut writer: Option<BufWriter<std::fs::File>> = None;
        let mut bytes = Vec::with_capacity(CHUNK_FRAMES * 8);
        let audible = render_blocks(
            tools,
            project,
            sequence_id,
            duration,
            cancellation,
            |block| {
                let writer = match writer.as_mut() {
                    Some(writer) => writer,
                    None => writer.insert(BufWriter::new(std::fs::File::create(&file.path)?)),
                };
                bytes.clear();
                for sample in block {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                writer.write_all(&bytes)?;
                Ok(())
            },
        )?;
        if let Some(mut writer) = writer {
            writer.flush()?;
        }
        Ok(audible.then_some(file))
    }

    /// Renders only `track` of the sequence (other audio tracks muted, solos
    /// cleared) through the shared mix, for single-track exports. A ducking
    /// track still ducks under the unmuted voice tracks.
    pub(super) fn render_track(
        tools: (&Path, &Path),
        project: &Project,
        (sequence_id, track): (SequenceId, prism_core::TrackId),
        duration: RationalTime,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Self, ExportError> {
        Self::render_tracks(
            tools,
            project,
            (sequence_id, &[track]),
            duration,
            temporary_output,
            cancellation,
        )?
        .ok_or(ExportError::EmptyPlan)
    }

    /// Renders only `tracks` of the sequence (other audio tracks muted,
    /// solos cleared) through the shared mix, as single-track exports and
    /// stems (#674) do; `None` when nothing in them is audible. A ducking
    /// track still ducks under the unmuted voice tracks, and a submix bus
    /// still shapes the tracks it carries.
    pub(super) fn render_tracks(
        tools: (&Path, &Path),
        project: &Project,
        (sequence_id, tracks): (SequenceId, &[prism_core::TrackId]),
        duration: RationalTime,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Option<Self>, ExportError> {
        let mut isolated = project.clone();
        let sequence = isolated
            .sequences
            .get_mut(&sequence_id)
            .ok_or(ExportError::SequenceNotFound)?;
        // A ducking track keeps hearing the voice tracks: they stay in the
        // mix with their faders down, since ducking listens before faders.
        let ducks = tracks
            .iter()
            .any(|track| project.track_audio(*track).ducking.is_some());
        let mut audio_tracks = Vec::new();
        for candidate in &mut sequence.tracks {
            if candidate.kind == prism_project::TrackKind::Audio {
                let silenced = !tracks.contains(&candidate.id);
                let keyed = silenced && ducks && project.track_audio(candidate.id).voice;
                candidate.muted |= silenced && !keyed;
                audio_tracks.push((candidate.id, keyed));
            }
        }
        for (track_id, keyed) in audio_tracks {
            let controls = isolated.track_audio(track_id);
            isolated.set_track_audio(
                track_id,
                prism_project::TrackAudio {
                    solo: false,
                    gain: if keyed { 0.0 } else { controls.gain },
                    ..controls
                },
            );
        }
        Self::render(
            tools,
            &isolated,
            sequence_id,
            duration,
            temporary_output,
            cancellation,
        )
    }
}

/// The exact samples sequence export encodes: the audible mix of
/// `sequence_id` from frame zero for the sequence duration, as interleaved
/// 48 kHz stereo `f32`. Empty when nothing is audible. Holds the whole mix
/// in memory, so it suits analysis and tests rather than long sequences.
///
/// # Errors
///
/// Returns [`ExportError`] for a missing sequence, unreadable media, decode
/// failure or cancellation.
pub fn render_sequence_audio(
    ffmpeg: &Path,
    ffprobe: &Path,
    project: &Project,
    sequence_id: SequenceId,
) -> Result<Vec<f32>, ExportError> {
    // As export hears it: interpreted sources, no disabled clips (#682).
    let conformed = super::frame_rates::conform(project)?;
    let project = conformed.as_ref().unwrap_or(project);
    let duration = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?
        .duration()?;
    let mut samples = Vec::new();
    render_blocks(
        (ffmpeg, ffprobe),
        project,
        sequence_id,
        duration,
        None,
        |block| {
            samples.extend_from_slice(block);
            Ok(())
        },
    )?;
    Ok(samples)
}

/// Renders the audible mix of `sequence_id` (what export would encode) as a
/// 16 kHz mono 16-bit WAV at `output`, the input speech recognition expects.
/// Returns `false`, writing nothing, when no audible track has clips.
///
/// # Errors
///
/// Returns [`ExportError`] for a missing sequence, unreadable media, a
/// failed conversion or cancellation.
pub fn render_sequence_speech_wav(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
    cancellation: Option<&ExportCancellation>,
) -> Result<bool, ExportError> {
    // As export hears it: interpreted sources, no disabled clips (#682).
    let conformed = super::frame_rates::conform(project)?;
    let project = conformed.as_ref().unwrap_or(project);
    let duration = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?
        .duration()?;
    let Some(mix) =
        MixAudioFile::render(tools, project, sequence_id, duration, output, cancellation)?
    else {
        return Ok(false);
    };
    let converted = std::process::Command::new(tools.0)
        .args(["-v", "error", "-nostdin", "-y", "-f", "f32le", "-ar"])
        .arg(MIX_SAMPLE_RATE.to_string())
        .args(["-ac", "2", "-i"])
        .arg(mix.path())
        .args(["-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(output)
        .output()?;
    if !converted.status.success() {
        return Err(ExportError::AudioDecode(
            String::from_utf8_lossy(&converted.stderr).trim().to_owned(),
        ));
    }
    Ok(true)
}

/// Renders the mix one chunk-sized block at a time, decoding the chunks each
/// block reads first, and hands every block to `sink`. Returns whether any
/// audible track has clips (if not, `sink` is never called).
pub(super) fn render_blocks(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    duration: RationalTime,
    cancellation: Option<&ExportCancellation>,
    sink: impl FnMut(&[f32]) -> Result<(), ExportError>,
) -> Result<bool, ExportError> {
    let total = duration.to_ticks(MIX_SAMPLE_RATE, RoundingMode::NearestTiesAway)?;
    render_range(
        tools,
        project,
        sequence_id,
        (0, total),
        |_| {},
        cancellation,
        sink,
    )
}

/// Renders mix frames `start..end` (48 kHz) through `sink`, after `adjust`
/// has had the plan; false when nothing is audible.
pub(super) fn render_range(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    (first, total): (i64, i64),
    adjust: impl FnOnce(&mut prism_audio::MixPlan),
    cancellation: Option<&ExportCancellation>,
    mut sink: impl FnMut(&[f32]) -> Result<(), ExportError>,
) -> Result<bool, ExportError> {
    let (ffmpeg, ffprobe) = tools;
    let sources = resolve_sources(ffprobe, project, sequence_id, cancellation)?;
    let (mut plan, keys) = build_mix_plan(project, sequence_id, &sources)
        .map_err(|error| ExportError::AudioDecode(error.to_string()))?;
    if plan.tracks.iter().all(|track| track.clips.is_empty()) {
        return Ok(false);
    }
    adjust(&mut plan);
    let by_key: BTreeMap<&AudioSourceKey, &AudioSource> = sources
        .values()
        .map(|source| (&source.key, source))
        .collect();
    let mut cache = AudioChunkCache::new(EXPORT_CACHE_BYTES);
    let mut decoder = FfmpegChunkDecoder::new(FfmpegReferenceDecoder::new(ffmpeg), TOOL_TIMEOUT);
    let mut scratch = MixScratch::default();
    let block = i64::try_from(CHUNK_FRAMES).map_err(|_| ExportError::InvalidRange)?;
    let mut samples = vec![0.0_f32; CHUNK_FRAMES * 2];
    let mut start = first;
    while start < total {
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let frames = block.min(total - start);
        for key in plan_mix_chunks(&plan, &keys, start, frames) {
            if cache.contains(&key) {
                continue;
            }
            // Re-timed streams decode from the same file as normal speed.
            let source = by_key
                .get(&key.source.at_normal_speed())
                .ok_or_else(|| ExportError::AudioDecode("unknown audio source".to_owned()))?;
            let request = AudioChunkRequest {
                key,
                path: source.path.clone(),
                channels: source.channels,
            };
            let samples_decoded = decoder
                .decode(&request, &AtomicBool::new(false))
                .map_err(ExportError::AudioDecode)?;
            cache.insert(request.key, samples_decoded);
        }
        let out =
            &mut samples[..usize::try_from(frames).map_err(|_| ExportError::InvalidRange)? * 2];
        render_mix(
            &plan,
            &mut CachedMixSource::new(&keys, &mut cache),
            start,
            out,
            &mut scratch,
        )
        .map_err(|error| ExportError::AudioDecode(error.to_string()))?;
        sink(out)?;
        start += frames;
    }
    Ok(true)
}

impl Drop for MixAudioFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Fingerprints and inspects every media asset used by an audible clip.
fn resolve_sources(
    ffprobe: &Path,
    project: &Project,
    sequence_id: SequenceId,
    cancellation: Option<&ExportCancellation>,
) -> Result<BTreeMap<MediaAssetId, AudioSource>, ExportError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    let inspector = FfprobeInspector::new(ffprobe);
    let never = AtomicBool::new(false);
    let mut sources = BTreeMap::new();
    for clip in audible_tracks(project, sequence).flat_map(|track| &track.clips) {
        if sources.contains_key(&clip.media_id) {
            continue;
        }
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let media = project
            .media
            .get(&clip.media_id)
            .ok_or(ExportError::MissingMedia)?;
        if media.is_nested_sequence() {
            return Err(ExportError::NestedSequenceNotExported(clip.id));
        }
        let path = PathBuf::from(&media.source_path);
        if !path.is_file() {
            return Err(ExportError::InvalidSource(path));
        }
        let fingerprint = fingerprint_with_control(
            &path,
            MediaProcessControl {
                timeout: TOOL_TIMEOUT,
                cancelled: &never,
            },
        )?;
        let channels = inspector
            .inspect(&path)?
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Audio(audio) => Some(audio.channels.unwrap_or(2)),
                _ => None,
            })
            .ok_or_else(|| ExportError::MissingAudioStream(path.clone()))?;
        sources.insert(
            clip.media_id,
            AudioSource {
                path,
                key: AudioSourceKey {
                    sha256: fingerprint.sha256,
                    byte_length: fingerprint.byte_length,
                    audio_ordinal: 0,
                    speed: prism_project::NORMAL_SPEED,
                    maintain_pitch: true,
                },
                channels,
            },
        );
    }
    Ok(sources)
}

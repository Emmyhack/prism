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

    /// Renders the audible mix of `sequence_id` over `duration`. Returns
    /// `None` when no audible track has clips.
    pub(super) fn render(
        tools: (&Path, &Path),
        project: &Project,
        sequence_id: SequenceId,
        duration: RationalTime,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Option<Self>, ExportError> {
        let (ffmpeg, ffprobe) = tools;
        let sources = resolve_sources(ffprobe, project, sequence_id, cancellation)?;
        let (plan, keys) = build_mix_plan(project, sequence_id, &sources)
            .map_err(|error| ExportError::AudioDecode(error.to_string()))?;
        if plan.tracks.iter().all(|track| track.clips.is_empty()) {
            return Ok(None);
        }
        let by_key: BTreeMap<&AudioSourceKey, &AudioSource> = sources
            .values()
            .map(|source| (&source.key, source))
            .collect();
        let file = Self {
            path: temporary_output.with_extension("mix.f32"),
        };
        let mut writer = BufWriter::new(std::fs::File::create(&file.path)?);
        let total = duration.to_ticks(MIX_SAMPLE_RATE, RoundingMode::NearestTiesAway)?;
        let mut cache = AudioChunkCache::new(EXPORT_CACHE_BYTES);
        let mut decoder =
            FfmpegChunkDecoder::new(FfmpegReferenceDecoder::new(ffmpeg), TOOL_TIMEOUT);
        let mut scratch = MixScratch::default();
        let block = i64::try_from(CHUNK_FRAMES).map_err(|_| ExportError::InvalidRange)?;
        let mut samples = vec![0.0_f32; CHUNK_FRAMES * 2];
        let mut bytes = Vec::with_capacity(CHUNK_FRAMES * 8);
        let mut start = 0_i64;
        while start < total {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            let frames = block.min(total - start);
            for key in plan_mix_chunks(&plan, &keys, start, frames) {
                if cache.contains(&key) {
                    continue;
                }
                let source = by_key
                    .get(&key.source)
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
            bytes.clear();
            for sample in out.iter() {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            writer.write_all(&bytes)?;
            start += frames;
        }
        writer.flush()?;
        Ok(Some(file))
    }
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
                },
                channels,
            },
        );
    }
    Ok(sources)
}

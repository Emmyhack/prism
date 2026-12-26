//! Opt-in end-to-end check: the buffer worker decodes real chunks with
//! `FFmpeg` at the positions the planner names.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_media::{FfmpegReferenceDecoder, MediaProcessControl, MixAudioRequest};
use prism_playback::{
    AudioBufferWorker, AudioSource, AudioSourceKey, CHUNK_FRAMES, FfmpegChunkDecoder,
    plan_audio_chunks,
};
use prism_project::{Clip, ClipTransform, MediaAsset, Project, Sequence, Track, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[test]
#[ignore = "requires PRISM_FFMPEG"]
#[allow(clippy::too_many_lines)]
fn worker_fills_planned_chunks_that_match_one_continuous_decode()
-> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let directory =
        std::env::temp_dir().join(format!("prism-audio-buffers-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let path = directory.join("tone.wav");
    let status = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=44100:duration=4",
        ])
        .arg(&path)
        .status()?;
    assert!(status.success());

    // One clip playing source 1.25-3.25 s at timeline 0.
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Buffers");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: path.display().to_string(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Audio,
                clips: vec![Clip {
                    speed: prism_project::NORMAL_SPEED,
                    id: ClipId::new(),
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::new(5, 4)?,
                    source_duration: RationalTime::from_integer(2),
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    let fingerprint = prism_media::fingerprint(&path)?;
    let sources = BTreeMap::from([(
        media_id,
        AudioSource {
            path: path.clone(),
            key: AudioSourceKey {
                sha256: fingerprint.sha256,
                byte_length: fingerprint.byte_length,
                audio_ordinal: 0,
                speed: prism_timeline::RationalTime::from_integer(1),
                maintain_pitch: true,
            },
            channels: 1,
        },
    )]);
    let plan = plan_audio_chunks(
        &project,
        sequence_id,
        RationalTime::ZERO,
        RationalTime::from_integer(10),
        &sources,
    )?;
    let indexes: Vec<u64> = plan.iter().map(|request| request.key.index).collect();
    assert_eq!(indexes, vec![1, 2, 3]);

    let decoder = FfmpegReferenceDecoder::new(&ffmpeg);
    let worker = AudioBufferWorker::spawn(
        64 << 20,
        FfmpegChunkDecoder::new(decoder.clone(), Duration::from_secs(30)),
    );
    worker.prefetch(1, plan.clone());
    assert!(worker.wait_idle(Duration::from_secs(60)));
    assert!(worker.take_failures().is_empty());

    let whole = decoder.decode_mix_audio_with_control(
        MixAudioRequest {
            path: &path,
            audio_ordinal: 0,
            source_channels: 1,
            start_frame: 0,
            frames: 4 * CHUNK_FRAMES,
            preroll_frames: 0,
            speed: prism_timeline::RationalTime::from_integer(1),
            maintain_pitch: true,
        },
        MediaProcessControl {
            timeout: Duration::from_secs(30),
            cancelled: &AtomicBool::new(false),
        },
    )?;
    let cache = worker.cache();
    let mut cache = cache.lock().map_err(|_| "poisoned cache")?;
    for request in &plan {
        let chunk = cache.get(&request.key).ok_or("chunk was not cached")?;
        assert_eq!(chunk.len(), CHUNK_FRAMES * 2);
        let offset = usize::try_from(request.key.index)? * CHUNK_FRAMES * 2;
        let worst = chunk
            .iter()
            .zip(&whole[offset..offset + chunk.len()])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            worst < 1e-4,
            "chunk {} differs by {worst}",
            request.key.index
        );
    }
    drop(cache);
    drop(worker);
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}

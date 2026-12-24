//! Opt-in basic MP4 export verification against the generated fixture.

use prism_audio::{AudioAnalysis, measure_integrated_loudness};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId};
use prism_export::{
    BasicMp4ExportRequest, BasicMp4Exporter, SequenceMp4ExportRequest, SingleTrackMp4ExportRequest,
    VideoAudioMp4ExportRequest, plan_single_video_track,
};
use prism_media::{FfmpegReferenceDecoder, FfprobeInspector, StreamKind};
use prism_persistence::{load, save_atomic};
use prism_project::{
    AnimatedProperty, Clip, ClipTransform, KeyframeInterpolation, MediaAsset, Project, RgbaColor,
    Sequence, SequenceCanvas, Title, TitleAlignment, TitleFontWeight, TitleStroke, Track,
    TrackKind, Transition, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::{fs, path::PathBuf};
use uuid::Uuid;

/// Checks frame hashes against the known goldens. Encoders and scalers
/// change their exact output between `FFmpeg` releases, so each golden is
/// kept per release (`FFmpeg` 9.0.2, then 9.1); the export must match one
/// of them completely. The 9.1 goldens of the keyframed and multitrack
/// exports were taken again when each track was snapped to the frame grid
/// (issue #522); their 9.0.2 goldens predate that. The export-versus-preview error limits after each
/// check are the same for every release.
fn assert_golden<const N: usize>(actual: &[String], goldens: &[[&str; N]]) {
    assert!(
        goldens.iter().any(|golden| actual == golden.as_slice()),
        "{actual:?} matches no known golden: {goldens:?}"
    );
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn exports_validated_source_range_and_decodes_result() -> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory = std::env::temp_dir().join(format!("prism-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("range.mp4");
    let request = BasicMp4ExportRequest {
        source: fixture,
        source_start: RationalTime::new(1, 4)?,
        duration: RationalTime::new(1, 2)?,
        output: output.clone(),
    };
    let report = BasicMp4Exporter::new(&ffmpeg, &ffprobe).export(&request)?;
    assert_eq!(report.output, output);
    assert!(report.byte_length > 0);
    assert!(report.has_video);
    assert!(report.has_audio);

    let independently_probed = FfprobeInspector::new(&ffprobe).inspect(&output)?;
    assert!(
        independently_probed
            .duration
            .is_some_and(RationalTime::is_positive)
    );
    let video = independently_probed
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video),
            StreamKind::Audio(_) | StreamKind::Other { .. } => None,
        })
        .ok_or("exported video stream was missing")?;
    assert_eq!(video.width, Some(320));
    assert_eq!(video.height, Some(180));
    let decoded = FfmpegReferenceDecoder::new(&ffmpeg).decode_video_frame_rgba(
        &output,
        0,
        RationalTime::new(1, 4)?,
        320,
        180,
    )?;
    assert_eq!(decoded.rgba.len(), 320 * 180 * 4);

    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn renders_single_track_clips_and_black_gaps() -> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-sequence-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("sequence.mp4");
    let mut project = Project::new("Sequence export");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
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
                id: track_id,
                kind: TrackKind::Video,
                clips: vec![
                    Clip {
                        speed: prism_project::NORMAL_SPEED,
                        id: ClipId::new(),
                        media_id,
                        timeline_start: RationalTime::new(1, 5)?,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::new(1, 5)?,
                        transform: prism_project::ClipTransform::default(),
                    },
                    Clip {
                        speed: prism_project::NORMAL_SPEED,
                        id: ClipId::new(),
                        media_id,
                        timeline_start: RationalTime::new(3, 5)?,
                        source_start: RationalTime::new(1, 2)?,
                        source_duration: RationalTime::new(1, 5)?,
                        transform: prism_project::ClipTransform::default(),
                    },
                ],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.validate()?;
    let report = BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_single_video_track(
        &project,
        sequence_id,
        track_id,
        &SingleTrackMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            output: output.clone(),
        },
    )?;
    assert!(report.has_video);
    assert!(!report.has_audio);
    assert!(report.duration >= RationalTime::new(4, 5)?);
    assert!(report.duration <= RationalTime::new(5, 6)?);

    let decoder = FfmpegReferenceDecoder::new(&ffmpeg);
    let gap = decoder.decode_video_frame_rgba(&output, 0, RationalTime::new(1, 10)?, 320, 180)?;
    let clip = decoder.decode_video_frame_rgba(&output, 0, RationalTime::new(3, 10)?, 320, 180)?;
    assert_ne!(gap.sha256(), clip.sha256());

    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn muxes_synchronized_video_and_audio_tracks() -> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-av-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("combined.mp4");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let video_track_id = TrackId::new();
    let audio_track_id = TrackId::new();
    let source_start = RationalTime::new(1, 10)?;
    let source_duration = RationalTime::new(1, 2)?;
    let clip = |kind, track_id| Track {
        id: track_id,
        kind,
        clips: vec![Clip {
            speed: prism_project::NORMAL_SPEED,
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start,
            source_duration,
            transform: prism_project::ClipTransform::default(),
        }],
        locked: false,
        visible: true,
        muted: false,
    };
    let mut project = Project::new("Combined export");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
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
            tracks: vec![
                clip(TrackKind::Video, video_track_id),
                clip(TrackKind::Audio, audio_track_id),
            ],
        },
    );
    project.validate()?;
    let report = BasicMp4Exporter::new(ffmpeg, ffprobe.clone()).export_single_video_audio_track(
        &project,
        sequence_id,
        video_track_id,
        audio_track_id,
        &VideoAudioMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    assert!(report.has_video);
    assert!(report.has_audio);
    assert!(report.byte_length > 0);
    let inspected = FfprobeInspector::new(ffprobe).inspect(&output)?;
    assert!(
        inspected
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, StreamKind::Audio(_)))
    );
    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn saved_project_reopens_with_identical_export_plan_and_timing()
-> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-reopen-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let project_path = test_directory.join("workflow.prism");
    let output = test_directory.join("reopened.mp4");
    let mut project = Project::new("Saved export workflow");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    CommandEngine::execute_transaction(
        &mut project,
        "Build export timeline",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: fixture.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::new(1, 5)?,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::new(1, 5)?,
                source_start: RationalTime::new(1, 2)?,
                source_duration: RationalTime::new(1, 5)?,
            },
        ],
    )?;
    let original_plan = plan_single_video_track(&project, sequence_id, track_id)?;
    save_atomic(&project, &project_path)?;
    let reopened = load(&project_path)?;
    let reopened_plan = plan_single_video_track(&reopened, sequence_id, track_id)?;
    assert_eq!(reopened_plan, original_plan);
    assert_eq!(reopened.revision(), project.revision());

    let report = BasicMp4Exporter::new(ffmpeg, ffprobe).export_single_video_track(
        &reopened,
        sequence_id,
        track_id,
        &SingleTrackMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            output: output.clone(),
        },
    )?;
    assert!(report.duration >= original_plan.duration);
    assert!(
        report.duration
            <= original_plan
                .duration
                .checked_add(RationalTime::new(1, 30)?)?
    );

    fs::remove_file(&output)?;
    fs::remove_file(&project_path)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
#[allow(clippy::too_many_lines)]
fn exports_multitrack_dissolves_and_mixed_audio_with_golden_evidence()
-> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-complete-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("complete.mp4");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let video_track_id = TrackId::new();
    let overlay_track_id = TrackId::new();
    let audio_track_a = TrackId::new();
    let audio_track_b = TrackId::new();
    let clip_a = ClipId::new();
    let clip_b = ClipId::new();
    let clip_c = ClipId::new();
    let video_clip = |id, timeline_start, source_start| Clip {
        speed: prism_project::NORMAL_SPEED,
        id,
        media_id,
        timeline_start,
        source_start,
        source_duration: RationalTime::new(1, 5).unwrap_or(RationalTime::ZERO),
        transform: prism_project::ClipTransform::default(),
    };
    let audio_clip = || Clip {
        speed: prism_project::NORMAL_SPEED,
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::new(1, 10).unwrap_or(RationalTime::ZERO),
        source_duration: RationalTime::new(3, 5).unwrap_or(RationalTime::ZERO),
        transform: prism_project::ClipTransform::default(),
    };
    let mut project = Project::new("Complete sequence export");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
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
            transitions: vec![
                Transition {
                    id: TransitionId::new(),
                    outgoing_clip: clip_a,
                    incoming_clip: clip_b,
                    duration: RationalTime::new(1, 10)?,
                    alignment: TransitionAlignment::Centered,
                    kind: TransitionKind::Dissolve,
                },
                Transition {
                    id: TransitionId::new(),
                    outgoing_clip: clip_b,
                    incoming_clip: clip_c,
                    duration: RationalTime::new(1, 10)?,
                    alignment: TransitionAlignment::Centered,
                    kind: TransitionKind::Dissolve,
                },
            ],
            titles: Vec::new(),
            tracks: vec![
                Track {
                    id: video_track_id,
                    kind: TrackKind::Video,
                    clips: vec![
                        video_clip(clip_a, RationalTime::ZERO, RationalTime::new(1, 10)?),
                        video_clip(clip_b, RationalTime::new(1, 5)?, RationalTime::new(2, 5)?),
                        video_clip(clip_c, RationalTime::new(2, 5)?, RationalTime::new(7, 10)?),
                    ],
                    locked: false,
                    visible: true,
                    muted: false,
                },
                Track {
                    id: overlay_track_id,
                    kind: TrackKind::Video,
                    clips: vec![video_clip(
                        ClipId::new(),
                        RationalTime::new(1, 5)?,
                        RationalTime::ZERO,
                    )],
                    locked: false,
                    visible: true,
                    muted: false,
                },
                Track {
                    id: audio_track_a,
                    kind: TrackKind::Audio,
                    clips: vec![audio_clip()],
                    locked: false,
                    visible: true,
                    muted: false,
                },
                Track {
                    id: audio_track_b,
                    kind: TrackKind::Audio,
                    clips: vec![audio_clip()],
                    locked: false,
                    visible: true,
                    muted: false,
                },
            ],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    let report = BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    assert!(report.has_video);
    assert!(report.has_audio);
    let decoder = FfmpegReferenceDecoder::new(&ffmpeg);
    let mut hashes = Vec::new();
    for time in [1_i64, 2, 3, 4, 5] {
        hashes.push(
            decoder
                .decode_video_frame_rgba(&output, 0, RationalTime::new(time, 10)?, 320, 180)?
                .sha256(),
        );
    }
    let mono = decoder.decode_audio_mono_f32(&output, 0, 48_000, 28_800)?;
    let analysis = AudioAnalysis::analyze(&mono);
    let mut stereo = Vec::with_capacity(mono.len().saturating_mul(2));
    for sample in mono {
        stereo.extend([sample, sample]);
    }
    let loudness = measure_integrated_loudness(&stereo, 48_000)?;
    assert_golden(
        &hashes,
        &[
            [
                "1f074eedf2368d896e5fd91ca01323e41aaa885b1aa0f49cad59d3cd613c0caa",
                "b0c544047ee931f6b0d1ee20960d5954aee158bd2417903c47a619dae872bf36",
                "ff20fb4bc1aef07a15f8dd4d4fc6f5c4f5680396f1a2ce970b613bb479e30b2d",
                "1c339bf57c4e7f2f34ba5b607922d98a4edc131274f26ce6c1535f64f60d01c2",
                "e6124509df1f35e8cc19c12c691f8cc83dadb92364d236cb2b67506713c9b56a",
            ],
            [
                "568abb4174f8d7956db35d5c0977060d788c1248a0c2976f6f92f74798b210de",
                "6f95e7a078244345d685d95bd2f19acfc1ed662fa3d817d59003fba938b1f8d3",
                "f9024e7f56007b9f2c8374f5bb00f91161006d76b925cca3e468733611ead99f",
                "7aee695d74597ebbae13365fe6d6d3616c5ce8b1a73019ab848b20e8e4d9510d",
                "db946d842fe09ec45ecb4413bf7d75f467c88cacdd28dbfa52717ba4e867474e",
            ],
        ],
    );
    // Task 8: audio is rendered by the shared mix renderer, which maps the
    // mono fixture to both channels at full level. The previous FFmpeg graph
    // used FFmpeg's mono-to-stereo upmix, 3 dB lower, so these gates moved
    // from peak 0.184210 / -15.039 LUFS by about +3 dB (+2.998 LU measured;
    // 20 log10(sqrt 2) = 3.010).
    // The decoded AAC peak and loudness also differ by FFmpeg release
    // (9.0.2, then 9.1).
    assert!(
        [0.264_041, 0.261_215]
            .iter()
            .any(|peak| (analysis.peak - peak).abs() <= 0.000_010),
        "peak {}",
        analysis.peak
    );
    assert!(
        [-12.041, -12.028]
            .iter()
            .any(|lufs| (loudness.lufs - lufs).abs() <= 0.010),
        "loudness {} LUFS",
        loudness.lufs
    );
    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
#[allow(clippy::too_many_lines)]
fn exports_command_applied_keyframed_transform_with_golden_frame()
-> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-transform-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("transformed.mp4");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    let clip_id = ClipId::new();
    let transform = ClipTransform {
        position_x: 24.0,
        position_y: -12.0,
        scale_x: 0.75,
        scale_y: 0.75,
        rotation_degrees: 12.0,
        opacity: 0.65,
        crop_left: 0.1,
        crop_top: 0.05,
        crop_right: 0.15,
        crop_bottom: 0.1,
        ..ClipTransform::default()
    };
    let mut project = Project::new("Transformed export");
    CommandEngine::execute_transaction(
        &mut project,
        "Build transformed timeline",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: fixture.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: clip_id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::new(1, 10)?,
                source_duration: RationalTime::new(1, 2)?,
            },
            Command::SetClipTransform {
                sequence_id,
                track_id,
                clip_id,
                transform,
            },
            Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property: AnimatedProperty::Opacity,
                time: RationalTime::ZERO,
                value: 0.2,
                interpolation: KeyframeInterpolation::EaseInOut,
            },
            Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property: AnimatedProperty::Opacity,
                time: RationalTime::new(2, 5)?,
                value: 1.0,
                interpolation: KeyframeInterpolation::Linear,
            },
            Command::SetSequenceCanvas {
                sequence_id,
                canvas: SequenceCanvas::new(320, 180)?,
            },
        ],
    )?;
    BasicMp4Exporter::new(&ffmpeg, ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let decoder = FfmpegReferenceDecoder::new(ffmpeg);
    let sample_time = RationalTime::new(7, 30)?;
    let frame = decoder.decode_video_frame_rgba(&output, 0, sample_time, 320, 180)?;
    assert_golden(
        &[frame.sha256()],
        &[
            ["fc125d20abf4f0edcbbcaa61207ab782778c87dfd5f79da36d631d1e51a9bf12"],
            ["b78e2e5c92eedc53342016f51b5b9c3e9ad04b3a7440bd6f742c92850819e409"],
        ],
    );
    let mut preview_graph = "[0:v:0]setpts=PTS-STARTPTS[program_raw];".to_owned();
    preview_graph.push_str(&prism_render::ffmpeg_composited_clip_transform_filter(
        "program_raw",
        "program",
        320,
        180,
        project.evaluate_clip_transform(
            &project.sequences[&sequence_id].tracks[0].clips[0],
            sample_time,
        ),
        "",
    )?);
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let preview = decoder.decode_video_frame_rgba_filtered_with_control(
        &fixture,
        RationalTime::new(1, 10)?.checked_add(sample_time)?,
        320,
        180,
        &preview_graph,
        "program",
        prism_media::MediaProcessControl {
            timeout: std::time::Duration::from_secs(5),
            cancelled: &cancelled,
        },
    )?;
    assert_golden(
        &[preview.sha256()],
        &[
            ["6b56d6381cab737209cced82928cae5040f094e2c4e0403bf0f929d2ab9fbb8b"],
            ["eb08f759ca24a28bc1d1214fd6b9eef275c6d81ed133572d6e29a88b5a74ca48"],
        ],
    );
    let absolute_error: u64 = frame
        .rgba
        .iter()
        .zip(&preview.rgba)
        .map(|(exported, previewed)| u64::from(exported.abs_diff(*previewed)))
        .sum();
    let mut channel_error = [0_u64; 4];
    for (index, (exported, previewed)) in frame.rgba.iter().zip(&preview.rgba).enumerate() {
        channel_error[index % 4] += u64::from(exported.abs_diff(*previewed));
    }
    assert!(
        absolute_error <= u64::try_from(frame.rgba.len())?.saturating_mul(6),
        "preview/export mean absolute pixel error exceeded 6; total={absolute_error}; channels={channel_error:?}; exported_center={:?}; preview_center={:?}",
        &frame.rgba[115_840..115_844],
        &preview.rgba[115_840..115_844]
    );
    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
#[allow(clippy::too_many_lines)]
fn exports_command_applied_title_with_preview_equivalence() -> Result<(), Box<dyn std::error::Error>>
{
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-title-export-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let output = test_directory.join("title.mp4");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    let title = Title {
        id: TitleId::new(),
        text: "Prism\nProgrammable video".to_owned(),
        font_family: "Inter".to_owned(),
        font_size: 24.0,
        font_weight: TitleFontWeight::Bold,
        alignment: TitleAlignment::Center,
        fill: RgbaColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            alpha: 1.0,
        },
        stroke: Some(TitleStroke {
            color: RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            },
            width: 1.0,
        }),
        background: Some(RgbaColor {
            red: 0.05,
            green: 0.1,
            blue: 0.2,
            alpha: 0.75,
        }),
        start: RationalTime::new(1, 10)?,
        duration: RationalTime::new(3, 10)?,
    };
    let mut project = Project::new("Title export");
    CommandEngine::execute_transaction(
        &mut project,
        "Build titled timeline",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: fixture.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::SetSequenceCanvas {
                sequence_id,
                canvas: SequenceCanvas::new(320, 180)?,
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::new(1, 10)?,
                source_duration: RationalTime::new(1, 2)?,
            },
            Command::AddTitle {
                sequence_id,
                title: title.clone(),
            },
        ],
    )?;
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let decoder = FfmpegReferenceDecoder::new(&ffmpeg);
    let timeline_time = RationalTime::new(1, 4)?;
    let exported = decoder.decode_video_frame_rgba(&output, 0, timeline_time, 320, 180)?;
    // Every line's background is drawn before any text, so the second
    // line's box no longer dims the bottom of the first line's letters.
    assert_golden(
        &[exported.sha256()],
        &[
            ["467569f11157afbdc779cd9c6b4a12dcfbf716c3625b03774b0ec8bb2425da0d"],
            ["6fd2c2d45fa91f9bb40265a2907df2fb89862fc07cc45d2f3e53140755394233"],
        ],
    );

    let source_time = RationalTime::new(7, 20)?;
    let mut graph = "[0:v:0]setpts=PTS-STARTPTS[program_raw];".to_owned();
    graph.push_str(&prism_render::ffmpeg_composited_clip_transform_filter(
        "program_raw",
        "program",
        320,
        180,
        ClipTransform::default(),
        "",
    )?);
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let mut preview = decoder.decode_video_frame_rgba_filtered_with_control(
        &fixture,
        source_time,
        320,
        180,
        &graph,
        "program",
        prism_media::MediaProcessControl {
            timeout: std::time::Duration::from_secs(5),
            cancelled: &cancelled,
        },
    )?;
    prism_render::render_titles_rgba8(
        &mut preview.rgba,
        preview.width,
        preview.height,
        &[title],
        timeline_time,
    )?;
    let absolute_error: u64 = exported
        .rgba
        .iter()
        .zip(&preview.rgba)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    assert!(
        absolute_error <= u64::try_from(exported.rgba.len())?.saturating_mul(7),
        "preview/export mean absolute pixel error exceeded 7: {absolute_error}"
    );
    fs::remove_file(&output)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

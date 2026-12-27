//! Opt-in checks that every sequence export format (`docs/QUESTIONS.md`,
//! "Export formats") writes a file players read: the codecs, frame size and
//! rate, duration and the mix's level, embedded captions in the format's
//! subtitle codec, and audio-only exports with no picture.

use prism_audio::measure_integrated_loudness;
use prism_commands::{Command, CommandEngine};
use prism_core::{CaptionId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, CaptionExport, DnxhrProfile, ExportError, ExportFormat, LoudnessTarget,
    ProResFlavour, SequenceExportOptions, SequenceMp4ExportRequest,
};
use prism_project::{Caption, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Seconds of media and of timeline.
const SECONDS: i64 = 2;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// A grey clip with a quiet 1 kHz tone.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=1000:d={length}:r=48000"))
        .args([
            "-filter_complex",
            "[1]volume=0.2,aformat=channel_layouts=stereo[a]",
        ])
        .args([
            "-map",
            "0",
            "-map",
            "[a]",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the fixture".into());
    }
    Ok(())
}

/// The clip on a video and an audio track, with one caption.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId)> {
    let mut project = Project::new("Formats");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio) = (TrackId::new(), TrackId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (id, kind) in [(video, TrackKind::Video), (audio, TrackKind::Audio)] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for track_id in [video, audio] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id: prism_core::ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(SECONDS, 1)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.set_captions(
        sequence_id,
        vec![Caption {
            id: CaptionId::new(),
            start: RationalTime::ZERO,
            duration: RationalTime::from_integer(1),
            text: "Hello".to_owned(),
            words: Vec::new(),
            style: None,
        }],
    );
    Ok((project, sequence_id))
}

fn request(output: PathBuf) -> TestResult<SequenceMp4ExportRequest> {
    Ok(SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 800,
        audio_bitrate_kbps: 192,
        output,
    })
}

/// `ffprobe` fields for each stream, one line per stream.
fn streams(ffprobe: &Path, file: &Path) -> TestResult<Vec<String>> {
    let output = Process::new(ffprobe)
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_type,codec_name,profile,width,height,pix_fmt,r_frame_rate")
        .args(["-of", "compact=p=0"])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect())
}

/// The file's integrated loudness, decoded to 48 kHz stereo.
fn loudness(ffmpeg: &Path, file: &Path) -> TestResult<f64> {
    let decoded = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args([
            "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-",
        ])
        .output()?;
    if !decoded.status.success() {
        return Err("ffmpeg could not decode the export".into());
    }
    let stereo: Vec<f32> = decoded
        .stdout
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]]))
        .collect();
    Ok(measure_integrated_loudness(&stereo, 48_000)?.lufs)
}

/// Each video format with the codec, profile and pixel format `ffprobe`
/// reports, and its embedded caption codec.
fn video_cases() -> [(
    ExportFormat,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
); 12] {
    [
        (ExportFormat::H265Mp4, "hevc", "Main", "yuv420p", "mov_text"),
        (ExportFormat::Av1Mp4, "av1", "Main", "yuv420p", "mov_text"),
        (
            ExportFormat::ProRes(ProResFlavour::P4444Xq),
            "prores",
            "XQ",
            // FFmpeg's ProRes decoder reads 4444 as 12-bit.
            "yuv444p12le",
            "mov_text",
        ),
        (
            ExportFormat::ProRes(ProResFlavour::P4444),
            "prores",
            "4444",
            "yuv444p12le",
            "mov_text",
        ),
        (
            ExportFormat::ProRes(ProResFlavour::Hq),
            "prores",
            "HQ",
            "yuv422p10le",
            "mov_text",
        ),
        (
            ExportFormat::ProRes(ProResFlavour::Proxy),
            "prores",
            "Proxy",
            "yuv422p10le",
            "mov_text",
        ),
        (
            ExportFormat::Dnxhr(DnxhrProfile::Lb),
            "dnxhd",
            "DNXHR LB",
            "yuv422p",
            "mov_text",
        ),
        (
            ExportFormat::Dnxhr(DnxhrProfile::Sq),
            "dnxhd",
            "DNXHR SQ",
            "yuv422p",
            "mov_text",
        ),
        (
            ExportFormat::Dnxhr(DnxhrProfile::Hq),
            "dnxhd",
            "DNXHR HQ",
            "yuv422p",
            "mov_text",
        ),
        (
            ExportFormat::Dnxhr(DnxhrProfile::Hqx),
            "dnxhd",
            "DNXHR HQX",
            "yuv422p10le",
            "mov_text",
        ),
        (
            ExportFormat::Dnxhr(DnxhrProfile::Dnx444),
            "dnxhd",
            "DNXHR 444",
            "yuv444p10le",
            "mov_text",
        ),
        (
            ExportFormat::Vp9WebM,
            "vp9",
            "Profile 0",
            "yuv420p",
            "webvtt",
        ),
    ]
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn every_video_format_exports_picture_sound_and_captions() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-formats-{}", Uuid::new_v4()));
    fs::create_dir(&folder)?;
    let fixture = folder.join("tone.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (project, sequence_id) = project(&fixture)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    for (format, video_codec, profile, pixels, subtitle_codec) in video_cases() {
        let output = folder.join(format!("film-{}.{}", format.id(), format.extension()));
        let export = exporter.export_sequence_with_options(
            &project,
            sequence_id,
            &request(output.clone())?,
            &SequenceExportOptions {
                format,
                loudness: Some(LoudnessTarget::WEB),
                captions: CaptionExport {
                    embed: true,
                    ..CaptionExport::default()
                },
                ..SequenceExportOptions::default()
            },
            None,
            |_| {},
        )?;
        assert!(
            export.report.has_video && export.report.has_audio,
            "{format:?}"
        );
        let seconds = export.report.duration.as_seconds_f64();
        assert!((seconds - 2.0).abs() < 0.1, "{format:?} lasts {seconds} s");
        let found = streams(&ffprobe, &output)?;
        let video = found
            .iter()
            .find(|line| line.contains("codec_type=video"))
            .ok_or("no video stream")?;
        assert!(
            video.contains(&format!("codec_name={video_codec}|"))
                && video.contains(&format!("profile={profile}|"))
                && video.contains("width=320|height=180")
                && video.contains(&format!("pix_fmt={pixels}|"))
                && video.contains("r_frame_rate=30/1"),
            "{format:?}: {video}"
        );
        assert!(
            found.iter().any(|line| line.contains("codec_type=subtitle")
                && line.contains(&format!("codec_name={subtitle_codec}|"))),
            "{format:?}: {found:?}"
        );
        let lufs = loudness(&ffmpeg, &output)?;
        assert!((lufs + 14.0).abs() < 0.5, "{format:?} at {lufs} LUFS");
    }
    fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn audio_only_formats_export_the_mix_alone() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-formats-{}", Uuid::new_v4()));
    fs::create_dir(&folder)?;
    let fixture = folder.join("tone.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (project, sequence_id) = project(&fixture)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    for (format, codec) in [(ExportFormat::Wav, "pcm_s24le"), (ExportFormat::Mp3, "mp3")] {
        let output = folder.join(format!("mix-{}.{}", format.id(), format.extension()));
        let export = exporter.export_sequence_with_options(
            &project,
            sequence_id,
            &request(output.clone())?,
            &SequenceExportOptions {
                format,
                loudness: Some(LoudnessTarget::WEB),
                captions: CaptionExport {
                    sidecar: true,
                    ..CaptionExport::default()
                },
                ..SequenceExportOptions::default()
            },
            None,
            |_| {},
        )?;
        assert!(
            !export.report.has_video && export.report.has_audio,
            "{format:?}"
        );
        let found = streams(&ffprobe, &output)?;
        assert_eq!(found.len(), 1, "{format:?}: {found:?}");
        assert!(
            found[0].contains(&format!("codec_name={codec}|")),
            "{found:?}"
        );
        let lufs = loudness(&ffmpeg, &output)?;
        assert!((lufs + 14.0).abs() < 0.5, "{format:?} at {lufs} LUFS");
        assert!(
            output.with_extension("srt").is_file(),
            "{format:?} caption file"
        );
    }

    // Captions in the picture are refused before any work.
    let output = folder.join("burned.wav");
    let refused = exporter.export_sequence_with_options(
        &project,
        sequence_id,
        &request(output.clone())?,
        &SequenceExportOptions {
            format: ExportFormat::Wav,
            captions: CaptionExport {
                burn_in: true,
                ..CaptionExport::default()
            },
            ..SequenceExportOptions::default()
        },
        None,
        |_| {},
    );
    assert!(
        matches!(refused, Err(ExportError::CaptionsNeedPicture)),
        "{refused:?}"
    );
    assert!(!output.exists());
    fs::remove_dir_all(&folder)?;
    Ok(())
}

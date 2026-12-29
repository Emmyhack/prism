//! Captions burn into the picture only while they are on screen, and the
//! sidecar `.srt` holds their text and timing. Opt-in: needs `PRISM_FFMPEG`
//! and `PRISM_FFPROBE`.

use prism_core::{CaptionId, ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, CaptionExport, CaptionSidecar, ExportError, SequenceMp4ExportRequest,
    sidecar_path,
};
use prism_project::{
    Caption, Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas,
    Track, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Brightest pixel of the bottom strip where captions sit, at `seconds`.
fn bottom_strip(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<f64> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=iw:30:0:ih*0.78,format=gray"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.is_empty() {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout.iter().copied().max().map_or(0.0, f64::from))
}

fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Captions");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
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
                kind: TrackKind::Video,
                clips: vec![Clip {
                    id: ClipId::new(),
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(3),
                    speed: NORMAL_SPEED,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_captions(
        sequence_id,
        vec![Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(1),
            duration: RationalTime::from_integer(1),
            text: "Hello there".to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }],
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn captions_burn_in_while_on_screen_and_write_a_sidecar() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-captions-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("blue.mp4");
    let status = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=30:d=3",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("captioned.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    let both = CaptionExport {
        burn_in: true,
        sidecar: true,
        ..CaptionExport::default()
    };
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    exporter.export_sequence_with_captions(
        &project,
        sequence_id,
        &request,
        both.clone(),
        None,
        |_| {},
    )?;

    // The caption's white text shows only from 1 s to 2 s; dark blue
    // otherwise.
    let (before, during, after) = (
        bottom_strip(&ffmpeg, &output, 0.5)?,
        bottom_strip(&ffmpeg, &output, 1.5)?,
        bottom_strip(&ffmpeg, &output, 2.5)?,
    );
    assert!(during > 200.0, "white text while shown: {during}");
    assert!(
        before < 80.0 && after < 80.0,
        "no caption outside it: {before} {after}"
    );
    assert_eq!(
        std::fs::read_to_string(sidecar_path(&output, CaptionSidecar::Srt))?,
        "1\n00:00:01,000 --> 00:00:02,000\nHello there\n\n"
    );

    // An existing sidecar is never replaced: refused before any work.
    let again = SequenceMp4ExportRequest {
        output: folder.join("captioned.mov"),
        ..request
    };
    std::fs::write(sidecar_path(&again.output, CaptionSidecar::Srt), "keep me")?;
    let refused =
        exporter.export_sequence_with_captions(&project, sequence_id, &again, both, None, |_| {});
    assert!(
        matches!(refused, Err(ExportError::SidecarExists(_))),
        "{refused:?}"
    );
    assert!(!again.output.exists());
    assert_eq!(
        std::fs::read_to_string(sidecar_path(&again.output, CaptionSidecar::Srt))?,
        "keep me"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// Each subtitle stream's codec, whether it is on by default and its name.
fn subtitle_streams(ffprobe: &Path, file: &Path) -> TestResult<Vec<String>> {
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "s"])
        .args([
            "-show_entries",
            "stream=codec_name:stream_tags=language,handler_name:stream_disposition=default",
        ])
        .args(["-of", "compact=p=0:nk=1"])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn caption_tracks_embed_as_subtitle_streams() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-embedded-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("blue.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi"])
        .args(["-i", "color=c=blue:s=320x180:r=30:d=3"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (mut project, sequence_id) = project(&media)?;
    project.add_caption_track(sequence_id, "Español")?;
    project.set_captions(
        sequence_id,
        vec![Caption {
            id: CaptionId::new(),
            start: RationalTime::new(3, 2)?,
            duration: RationalTime::new(1, 2)?,
            text: "Hola".to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }],
    );
    project.set_caption_track_language(sequence_id, 1, Some("spa"))?;
    project.select_caption_track(sequence_id, 0)?;
    let output = folder.join("embedded.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    let embed = CaptionExport {
        embed: true,
        ..CaptionExport::default()
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_captions(
        &project,
        sequence_id,
        &request,
        embed,
        None,
        |_| {},
    )?;
    assert_eq!(
        subtitle_streams(&ffprobe, &output)?,
        ["mov_text|1|und|Captions", "mov_text|0|spa|Español"]
    );
    let read = |stream: &str| -> TestResult<String> {
        let output = Command::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&output)
            .args(["-map", stream, "-f", "srt", "-"])
            .output()?;
        Ok(String::from_utf8(output.stdout)?)
    };
    assert_eq!(
        read("0:s:0")?,
        "1\n00:00:01,000 --> 00:00:02,000\nHello there\n\n"
    );
    assert_eq!(read("0:s:1")?, "1\n00:00:01,500 --> 00:00:02,000\nHola\n\n");
    let leftovers: Vec<_> = std::fs::read_dir(&folder)?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != "blue.mp4" && name != "embedded.mp4")
        .collect();
    assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");

    // Choosing one track embeds and writes only that one, on by default.
    let chosen = SequenceMp4ExportRequest {
        output: folder.join("spanish.mp4"),
        ..request
    };
    let only_spanish = CaptionExport {
        embed: true,
        sidecar: true,
        tracks: Some(vec![1]),
        ..CaptionExport::default()
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_captions(
        &project,
        sequence_id,
        &chosen,
        only_spanish,
        None,
        |_| {},
    )?;
    assert_eq!(
        subtitle_streams(&ffprobe, &chosen.output)?,
        ["mov_text|1|spa|Español"]
    );
    assert!(folder.join("spanish.Español.srt").exists());
    assert!(!folder.join("spanish.Captions.srt").exists());
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// The leftmost and rightmost columns of white text in the caption strip
/// at 1.5 s.
fn text_span(ffmpeg: &Path, file: &Path) -> TestResult<(usize, usize)> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", "1.5", "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "crop=iw:ih*0.4:0:ih*0.55,format=gray",
        ])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    let columns = output
        .stdout
        .iter()
        .enumerate()
        .filter(|(_, value)| **value > 200)
        .map(|(index, _)| index % 320);
    let left = columns.clone().min().ok_or("no caption text")?;
    let right = columns.max().ok_or("no caption text")?;
    Ok((left, right))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn burned_in_captions_draw_in_the_chosen_font() -> TestResult {
    use prism_project::{CaptionStyle, FontFamily};
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-caption-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("blue.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=blue:s=320x180:r=30:d=3")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let mut widths = Vec::new();
    for font in [
        FontFamily::Inter,
        FontFamily::Oswald,
        FontFamily::JetBrainsMono,
    ] {
        let (mut project, sequence_id) = project(&media)?;
        project.set_caption_style(
            sequence_id,
            Some(CaptionStyle {
                size: 0.1,
                background: None,
                font,
                ..CaptionStyle::STANDARD
            }),
        );
        project.validate()?;
        let output = folder.join(format!("{}.mp4", font.name().replace(' ', "")));
        let request = SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        };
        let burn = CaptionExport {
            burn_in: true,
            ..CaptionExport::default()
        };
        exporter.export_sequence_with_captions(
            &project,
            sequence_id,
            &request,
            burn,
            None,
            |_| {},
        )?;
        let (left, right) = text_span(&ffmpeg, &output)?;
        widths.push(right - left);
    }
    // "Hello there" is narrower in condensed Oswald and wider in fixed-width
    // JetBrains Mono than in Inter.
    let [inter, oswald, mono] = widths[..] else {
        return Err("three exports".into());
    };
    assert!(oswald + 15 < inter, "Oswald {oswald} vs Inter {inter}");
    assert!(mono > inter + 5, "JetBrains Mono {mono} vs Inter {inter}");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

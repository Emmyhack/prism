//! Opt-in qualification of the source formats Prism edits
//! (`docs/SUPPORTED_FORMATS.md`): for each camera, delivery and audio
//! format, a two-second source of a known colour and tone is made with the
//! configured `FFmpeg`, inspected, edited onto a sequence and exported to
//! H.264. The export must last two seconds, show the source's colour and
//! carry its sound at the source's loudness less the centre pan law's
//! 3 dB. A format whose encoder this
//! `FFmpeg` lacks is skipped and named.

use prism_audio::measure_integrated_loudness;
use prism_commands::{Command, CommandEngine};
use prism_core::{MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceExportOptions, SequenceMp4ExportRequest};
use prism_media::{FfprobeInspector, StreamKind};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::fmt::Write as _;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SECONDS: i64 = 2;
/// The sources' colour, as `FFmpeg` writes it and as RGB.
const COLOUR: &str = "0x4080c0";
const RGB: [i32; 3] = [0x40, 0x80, 0xc0];
/// What the centre pan law takes off a clip's loudness, in dB.
const PAN_LAW_DB: f64 = 3.0;

/// One source format: a name, the file extension, the encoders it needs,
/// the picture's size and rate (none for audio alone), and the `FFmpeg`
/// output arguments.
struct Source {
    name: &'static str,
    extension: &'static str,
    encoders: &'static [&'static str],
    picture: Option<(u32, u32, u32)>,
    args: &'static [&'static str],
}

const SOURCES: [Source; 17] = [
    Source {
        name: "H.264 and AAC in MP4",
        extension: "mp4",
        encoders: &["libx264", "aac"],
        picture: Some((320, 180, 30)),
        args: &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"],
    },
    Source {
        name: "H.265 and AAC in MOV",
        extension: "mov",
        encoders: &["libx265", "aac"],
        picture: Some((320, 180, 30)),
        args: &[
            "-c:v", "libx265", "-tag:v", "hvc1", "-pix_fmt", "yuv420p", "-c:a", "aac",
        ],
    },
    Source {
        name: "ProRes 422 HQ and 24-bit PCM in MOV",
        extension: "mov",
        encoders: &["prores_ks", "pcm_s24le"],
        picture: Some((320, 180, 24)),
        args: &[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "3",
            "-pix_fmt",
            "yuv422p10le",
            "-c:a",
            "pcm_s24le",
        ],
    },
    Source {
        name: "DNxHR HQ and 24-bit PCM in MXF",
        extension: "mxf",
        encoders: &["dnxhd", "pcm_s24le"],
        picture: Some((1280, 720, 25)),
        args: &[
            "-c:v",
            "dnxhd",
            "-profile:v",
            "dnxhr_hq",
            "-pix_fmt",
            "yuv422p",
            "-c:a",
            "pcm_s24le",
        ],
    },
    Source {
        name: "MPEG-2 and MP2 in MPEG-TS",
        extension: "ts",
        encoders: &["mpeg2video", "mp2"],
        picture: Some((320, 180, 25)),
        args: &["-c:v", "mpeg2video", "-q:v", "2", "-c:a", "mp2"],
    },
    Source {
        name: "VP9 and Opus in WebM",
        extension: "webm",
        encoders: &["libvpx-vp9", "libopus"],
        picture: Some((320, 180, 30)),
        args: &[
            "-c:v",
            "libvpx-vp9",
            "-deadline",
            "realtime",
            "-b:v",
            "0",
            "-crf",
            "30",
            "-c:a",
            "libopus",
        ],
    },
    Source {
        name: "AV1 and Opus in Matroska",
        extension: "mkv",
        encoders: &["libsvtav1", "libopus"],
        picture: Some((320, 180, 30)),
        args: &[
            "-c:v",
            "libsvtav1",
            "-preset",
            "12",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "libopus",
        ],
    },
    Source {
        name: "Motion JPEG and 16-bit PCM in AVI",
        extension: "avi",
        encoders: &["mjpeg", "pcm_s16le"],
        picture: Some((320, 180, 30)),
        args: &[
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-pix_fmt",
            "yuvj420p",
            "-c:a",
            "pcm_s16le",
        ],
    },
    Source {
        name: "DV (PAL) and 16-bit PCM in DV",
        extension: "dv",
        encoders: &["dvvideo", "pcm_s16le"],
        picture: Some((720, 576, 25)),
        args: &[
            "-c:v",
            "dvvideo",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "pcm_s16le",
        ],
    },
    Source {
        name: "FFV1 and FLAC in Matroska",
        extension: "mkv",
        encoders: &["ffv1", "flac"],
        picture: Some((320, 180, 30)),
        args: &["-c:v", "ffv1", "-c:a", "flac"],
    },
    Source {
        name: "24-bit WAV",
        extension: "wav",
        encoders: &["pcm_s24le"],
        picture: None,
        args: &["-c:a", "pcm_s24le"],
    },
    Source {
        name: "16-bit AIFF",
        extension: "aiff",
        encoders: &["pcm_s16be"],
        picture: None,
        args: &["-c:a", "pcm_s16be"],
    },
    Source {
        name: "FLAC",
        extension: "flac",
        encoders: &["flac"],
        picture: None,
        args: &["-c:a", "flac"],
    },
    Source {
        name: "MP3",
        extension: "mp3",
        encoders: &["libmp3lame"],
        picture: None,
        args: &["-c:a", "libmp3lame", "-b:a", "192k"],
    },
    Source {
        name: "AAC in M4A",
        extension: "m4a",
        encoders: &["aac"],
        picture: None,
        args: &["-c:a", "aac"],
    },
    Source {
        name: "Apple Lossless in M4A",
        extension: "m4a",
        encoders: &["alac"],
        picture: None,
        args: &["-c:a", "alac"],
    },
    Source {
        name: "Opus in Ogg",
        extension: "opus",
        encoders: &["libopus"],
        picture: None,
        args: &["-c:a", "libopus"],
    },
];

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// The encoders `ffmpeg` offers.
fn encoders(ffmpeg: &Path) -> TestResult<Vec<String>> {
    let output = Process::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()?;
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("------"))
        .skip(1)
        .filter_map(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .collect())
}

/// Makes `source` at `path`: a solid colour, if it has a picture, and a
/// quiet 1 kHz tone in stereo at 48 kHz.
fn make(ffmpeg: &Path, source: &Source, path: &Path) -> TestResult {
    let mut command = Process::new(ffmpeg);
    command.args(["-v", "error", "-y"]);
    if let Some((width, height, rate)) = source.picture {
        command.args(["-f", "lavfi", "-i"]).arg(format!(
            "color=c={COLOUR}:s={width}x{height}:r={rate}:d={SECONDS}"
        ));
    }
    command
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=1000:d={SECONDS}:r=48000"))
        .args(["-af", "volume=0.2,aformat=channel_layouts=stereo"])
        .args(["-t", &SECONDS.to_string()])
        .args(source.args)
        .arg(path);
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg could not make it: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(())
}

/// A project with `path` on a video track (when it has a picture) and an
/// audio track, at 320×180.
fn project(path: &Path, picture: bool) -> TestResult<(Project, SequenceId)> {
    let mut project = Project::new("Sources");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: path.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    let kinds: &[TrackKind] = if picture {
        &[TrackKind::Video, TrackKind::Audio]
    } else {
        &[TrackKind::Audio]
    };
    for kind in kinds {
        let track_id = TrackId::new();
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind: *kind,
        });
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id: prism_core::ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(SECONDS),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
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
        return Err("ffmpeg could not decode the sound".into());
    }
    let stereo: Vec<f32> = decoded
        .stdout
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]]))
        .collect();
    Ok(measure_integrated_loudness(&stereo, 48_000)?.lufs)
}

/// The export's centre pixel one second in, as RGB.
fn centre_pixel(ffmpeg: &Path, file: &Path) -> TestResult<[i32; 3]> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", "1", "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "crop=2:2:159:89",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()?;
    let bytes = output.stdout;
    if bytes.len() < 3 {
        return Err("ffmpeg could not decode a frame of the export".into());
    }
    Ok([bytes[0], bytes[1], bytes[2]].map(i32::from))
}

/// The export's duration in seconds.
fn duration(ffprobe: &Path, file: &Path) -> TestResult<f64> {
    let output = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?.trim().parse()?)
}

/// Checks one source end to end; the reason when it fails.
fn qualify(
    tools: (&Path, &Path),
    exporter: &BasicMp4Exporter,
    folder: &Path,
    index: usize,
    source: &Source,
) -> TestResult<String> {
    let (ffmpeg, ffprobe) = tools;
    let path = folder.join(format!("source-{index}.{}", source.extension));
    make(ffmpeg, source, &path)?;
    // Inspection: length, picture size and sound.
    let metadata = FfprobeInspector::new(ffprobe).inspect(&path)?;
    let length = metadata
        .duration
        .ok_or("inspection found no duration")?
        .as_seconds_f64();
    if (length - 2.0).abs() > 0.15 {
        return Err(format!("inspection reads {length:.3} s").into());
    }
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video),
            _ => None,
        });
    match (source.picture, video) {
        (Some((width, height, _)), Some(video))
            if video.width == Some(width) && video.height == Some(height) => {}
        (None, None) => {}
        (expected, found) => {
            return Err(format!("inspection reads picture {found:?}, not {expected:?}").into());
        }
    }
    if !metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Audio(_)))
    {
        return Err("inspection found no sound".into());
    }
    // Edit and export.
    let (project, sequence_id) = project(&path, source.picture.is_some())?;
    let output = folder.join(format!("export-{index}.mp4"));
    exporter.export_sequence_with_options(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 2_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
        &SequenceExportOptions::default(),
        None,
        |_| {},
    )?;
    let export_seconds = duration(ffprobe, &output)?;
    if (export_seconds - 2.0).abs() > 0.1 {
        return Err(format!("the export lasts {export_seconds:.3} s").into());
    }
    let mut detail = String::new();
    if source.picture.is_some() {
        let pixel = centre_pixel(ffmpeg, &output)?;
        if pixel
            .iter()
            .zip(RGB)
            .any(|(got, want)| (got - want).abs() > 12)
        {
            return Err(format!("the export shows {pixel:?}, not {RGB:?}").into());
        }
        write!(detail, "colour {pixel:?}; ")?;
    }
    let (before, after) = (loudness(ffmpeg, &path)?, loudness(ffmpeg, &output)?);
    // A centre-panned track mixes 3 dB down (the pan law), whatever the
    // format; anything else means the sound was decoded wrongly.
    if (before - PAN_LAW_DB - after).abs() > 0.75 {
        return Err(format!("loudness {before:.1} LUFS became {after:.1} LUFS").into());
    }
    write!(detail, "{after:.1} LUFS")?;
    Ok(detail)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn every_source_format_is_inspected_edited_and_exported() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let folder = std::env::temp_dir().join(format!("prism-source-formats-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let available = encoders(&ffmpeg)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let mut failures = Vec::new();
    let mut skipped = Vec::new();
    for (index, source) in SOURCES.iter().enumerate() {
        let missing: Vec<&str> = source
            .encoders
            .iter()
            .copied()
            .filter(|encoder| !available.iter().any(|found| found == encoder))
            .collect();
        if !missing.is_empty() {
            skipped.push(format!("{} (no {})", source.name, missing.join(", ")));
            continue;
        }
        match qualify((&ffmpeg, &ffprobe), &exporter, &folder, index, source) {
            Ok(detail) => eprintln!("ok   {}: {detail}", source.name),
            Err(error) => failures.push(format!("{}: {error}", source.name)),
        }
    }
    for name in &skipped {
        eprintln!("skip {name}");
    }
    fs::remove_dir_all(&folder)?;
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(
        skipped.len() < SOURCES.len() / 2,
        "most formats were skipped: {skipped:?}"
    );
    Ok(())
}

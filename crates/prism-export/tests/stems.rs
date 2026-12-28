//! Opt-in checks of audio stems (`docs/QUESTIONS.md`, "Audio stems
//! (#674)"): three tracks carry tones at 440 Hz, 1 kHz and 3 kHz. Stems
//! per track hold only their own tone; stems per submix hold their bus's
//! tracks together; a muted track makes no stem; and an export refuses to
//! replace a stem file before doing any work. Stems can instead ride in
//! the export as audio streams after the mix ("Stems inside the export
//! (#676)").

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, ExportError, ExportFormat, ProResFlavour, SequenceExportOptions,
    SequenceMp4ExportRequest, StemSet,
};
use prism_project::{AudioSubmix, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const TONES: [u32; 3] = [440, 1000, 3000];

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Two seconds of a `frequency` tone, with a black picture.
fn tone(ffmpeg: &Path, frequency: u32, output: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=black:s=64x64:r=25:d=2")
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f={frequency}:r=48000:d=2"))
        .args(["-c:v", "libx264", "-c:a", "pcm_s16le", "-shortest"])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make a tone".into());
    }
    Ok(())
}

/// A sequence with a picture and one audio track per tone; A1 is named
/// Dialogue, and A2 and A3 feed a Music bus.
fn project(sources: &[PathBuf]) -> TestResult<(Project, SequenceId, Vec<TrackId>)> {
    let mut project = Project::new("Stems");
    let sequence_id = SequenceId::new();
    let video = TrackId::new();
    let mut commands = vec![
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
        Command::CreateTrack {
            sequence_id,
            id: video,
            kind: TrackKind::Video,
        },
    ];
    let mut tracks = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let (media_id, track_id) = (MediaAssetId::new(), TrackId::new());
        tracks.push(track_id);
        commands.push(Command::ImportMedia {
            id: media_id,
            source_path: source.to_string_lossy().into_owned(),
        });
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind: TrackKind::Audio,
        });
        let clip = |track_id| Command::InsertClip {
            sequence_id,
            track_id,
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(2),
        };
        commands.push(clip(track_id));
        if index == 0 {
            commands.push(clip(video));
        }
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(64, 64)?)?;
    project.set_track_name(tracks[0], "Dialogue");
    project.set_audio_submix(
        1,
        Some(AudioSubmix {
            name: "Music".to_owned(),
            ..AudioSubmix::default()
        }),
    );
    project.set_track_submix(tracks[1], Some(1));
    project.set_track_submix(tracks[2], Some(1));
    Ok((project, sequence_id, tracks))
}

fn export(
    tools: (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    output: &Path,
    stems: StemSet,
) -> Result<prism_export::SequenceExport, ExportError> {
    export_with(
        tools,
        (project, sequence_id),
        output,
        &SequenceExportOptions {
            stems,
            ..SequenceExportOptions::default()
        },
    )
}

fn export_with(
    tools: (&Path, &Path),
    (project, sequence_id): (&Project, SequenceId),
    output: &Path,
    options: &SequenceExportOptions,
) -> Result<prism_export::SequenceExport, ExportError> {
    BasicMp4Exporter::new(tools.0, tools.1).export_sequence_with_options(
        project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 64,
            height: 64,
            frame_rate: RationalTime::from_integer(25),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.to_path_buf(),
        },
        options,
        None,
        |_| {},
    )
}

/// The left channel of `file`'s audio stream `stream`, checked to be 24-bit
/// 48 kHz stereo.
fn stream_samples(tools: (&Path, &Path), file: &Path, stream: usize) -> TestResult<Vec<f32>> {
    let (ffmpeg, ffprobe) = tools;
    let selected = format!("a:{stream}");
    let probe = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            &selected,
            "-show_entries",
            "stream=codec_name,sample_rate,channels",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    assert_eq!(
        String::from_utf8(probe.stdout)?.trim(),
        "pcm_s24le,48000,2",
        "{}",
        file.display()
    );
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args(["-map", &format!("0:{selected}")])
        .args(["-af", "pan=mono|c0=c0", "-f", "f32le", "-"])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect())
}

/// How strong `frequency` is in `samples` (48 kHz), by the Goertzel
/// algorithm, as an amplitude.
fn strength(samples: &[f32], frequency: u32) -> f64 {
    let omega = 2.0 * std::f64::consts::PI * f64::from(frequency) / 48_000.0;
    let coefficient = 2.0 * omega.cos();
    let (mut previous, mut before) = (0.0_f64, 0.0_f64);
    for sample in samples {
        let current = f64::from(*sample) + coefficient * previous - before;
        before = previous;
        previous = current;
    }
    let power = previous * previous + before * before - coefficient * previous * before;
    #[allow(clippy::cast_precision_loss)]
    let count = samples.len().max(1) as f64;
    2.0 * power.sqrt() / count
}

/// Which of [`TONES`] sound in `file`.
fn tones_in(tools: (&Path, &Path), file: &Path) -> TestResult<Vec<u32>> {
    tones_in_stream(tools, file, 0)
}

/// Which of [`TONES`] sound in `file`'s audio stream `stream`.
fn tones_in_stream(tools: (&Path, &Path), file: &Path, stream: usize) -> TestResult<Vec<u32>> {
    let samples = stream_samples(tools, file, stream)?;
    #[allow(clippy::cast_precision_loss)]
    let seconds = samples.len() as f64 / 48_000.0;
    assert!(
        (seconds - 2.0).abs() < 0.05,
        "{} lasts {seconds}",
        file.display()
    );
    Ok(TONES
        .into_iter()
        .filter(|tone| strength(&samples, *tone) > 0.05)
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn stems_hold_each_track_or_bus_and_never_replace_a_file() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    let folder = std::env::temp_dir().join(format!("prism-stems-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let mut sources = Vec::new();
    for frequency in TONES {
        let source = folder.join(format!("tone-{frequency}.mov"));
        tone(&ffmpeg, frequency, &source)?;
        sources.push(source);
    }
    let (mut project, sequence_id, tracks) = project(&sources)?;

    // One stem per track, each holding only its own tone.
    let film = folder.join("film.mp4");
    let done = export(tools, (&project, sequence_id), &film, StemSet::Tracks)?;
    let names: Vec<_> = done
        .stems
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .collect();
    assert_eq!(
        names,
        ["film A1 Dialogue.wav", "film A2.wav", "film A3.wav"]
    );
    for (stem, tone) in done.stems.iter().zip(TONES) {
        assert_eq!(tones_in(tools, stem)?, [tone], "{}", stem.display());
    }

    // An export over the same name refuses before writing anything.
    fs::remove_file(&film)?;
    assert!(matches!(
        export(tools, (&project, sequence_id), &film, StemSet::Tracks),
        Err(ExportError::SidecarExists(_))
    ));
    assert!(!film.exists(), "nothing was written");

    // One stem per bus: Music carries A2 and A3, Master carries A1. A
    // muted track is in no stem.
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("no sequence")?
        .tracks
        .iter_mut()
        .find(|track| track.id == tracks[2])
        .ok_or("no track")?
        .muted = true;
    let mix = folder.join("mix.mp4");
    let done = export(tools, (&project, sequence_id), &mix, StemSet::Submixes)?;
    assert_eq!(done.stems.len(), 2);
    assert_eq!(tones_in(tools, &folder.join("mix Music.wav"))?, [1000]);
    assert_eq!(tones_in(tools, &folder.join("mix Master.wav"))?, [440]);
    fs::remove_dir_all(&folder)?;
    Ok(())
}

/// The stream titles of `file`'s audio streams, in order.
fn audio_titles(ffprobe: &Path, file: &Path) -> TestResult<Vec<String>> {
    let probe = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a",
            "-show_entries",
            "stream_tags=handler_name,title",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(probe.stdout)?
        .lines()
        .map(|line| {
            line.split(',')
                .next_back()
                .unwrap_or_default()
                .trim()
                .to_owned()
        })
        .collect())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn stems_in_the_file_follow_the_mix_as_named_audio_streams() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    let folder = std::env::temp_dir().join(format!("prism-stems-in-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let mut sources = Vec::new();
    for frequency in TONES {
        let source = folder.join(format!("tone-{frequency}.mov"));
        tone(&ffmpeg, frequency, &source)?;
        sources.push(source);
    }
    let (project, sequence_id, _) = project(&sources)?;
    let options = |format| SequenceExportOptions {
        format,
        stems: StemSet::Tracks,
        stems_in_file: true,
        ..SequenceExportOptions::default()
    };

    // The mix first, then one stream per track, each holding its own tone.
    let film = folder.join("film.mov");
    let done = export_with(
        tools,
        (&project, sequence_id),
        &film,
        &options(ExportFormat::ProRes(ProResFlavour::Standard)),
    )?;
    assert!(done.stems.is_empty(), "no files beside it");
    assert_eq!(done.embedded_stems, ["A1 Dialogue", "A2", "A3"]);
    let written: Vec<_> = fs::read_dir(&folder)?
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.starts_with("film"))
        .collect();
    assert_eq!(written, ["film.mov"], "no temporary files are left");
    assert_eq!(tones_in_stream(tools, &film, 0)?, TONES);
    for (index, tone) in TONES.into_iter().enumerate() {
        assert_eq!(tones_in_stream(tools, &film, index + 1)?, [tone]);
    }
    let titles = audio_titles(&ffprobe, &film)?;
    assert_eq!(titles[1..], ["A1 Dialogue", "A2", "A3"]);

    // WAV and MP3 hold one mix, so stems cannot go inside them.
    assert!(matches!(
        export_with(
            tools,
            (&project, sequence_id),
            &folder.join("mix.wav"),
            &options(ExportFormat::Wav),
        ),
        Err(ExportError::StemsNeedVideo)
    ));
    fs::remove_dir_all(&folder)?;
    Ok(())
}

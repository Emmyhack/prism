//! Local transcription of a sequence's mix: the speech is recognised on this
//! machine and the cue times follow the clip's place on the timeline.
//! Opt-in: needs `PRISM_FFMPEG`, `PRISM_FFPROBE`, `PRISM_WHISPER` (the
//! `whisper-cli` executable), `PRISM_WHISPER_MODEL` (a ggml model file) and
//! the macOS `say` command to speak the test sentence. Without the whisper
//! variables or `say` it reports that and passes, since CI has no model.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{ExportCancellation, SequenceTranscriber};
use prism_media::WhisperTranscriber;
use prism_project::{Clip, ClipTransform, MediaAsset, Project, Sequence, Track, TrackKind};
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, PRISM_WHISPER and PRISM_WHISPER_MODEL"]
fn a_sequence_transcribes_locally_at_its_timeline_times() -> TestResult {
    let ffmpeg = variable("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let ffprobe = variable("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?;
    let (Some(whisper), Some(model)) = (variable("PRISM_WHISPER"), variable("PRISM_WHISPER_MODEL"))
    else {
        eprintln!("skipped: PRISM_WHISPER and PRISM_WHISPER_MODEL are not set");
        return Ok(());
    };
    let folder = std::env::temp_dir().join(format!("prism-transcription-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let spoken = folder.join("spoken.aiff");
    let said = Command::new("say")
        .arg("-o")
        .arg(&spoken)
        .arg("The quick brown fox jumps over the lazy dog.")
        .status();
    if !said.is_ok_and(|status| status.success()) {
        eprintln!("skipped: the say command is unavailable");
        return Ok(());
    }
    // Exactly 5 s of speech then silence, as a file a clip can use.
    let media = folder.join("speech.wav");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&spoken)
        .args(["-af", "apad", "-t", "5", "-ar", "48000", "-ac", "1"])
        .arg(&media)
        .status()?;
    assert!(status.success(), "could not prepare the speech");

    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Transcribe");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    // The speech starts 2 s into the sequence.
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
                    id: ClipId::new(),
                    media_id,
                    timeline_start: RationalTime::from_integer(2),
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(5),
                    speed: prism_project::NORMAL_SPEED,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.validate()?;

    let work = folder.join("work");
    std::fs::create_dir_all(&work)?;
    let transcriber =
        SequenceTranscriber::new(&ffmpeg, &ffprobe, WhisperTranscriber::new(&whisper, &model));
    let captions = transcriber.transcribe(
        &project,
        sequence_id,
        "auto",
        &work,
        &ExportCancellation::new(),
    )?;
    let text = captions
        .iter()
        .map(|caption| caption.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("fox") && text.contains("lazy dog"), "{text}");
    let first = captions.first().ok_or("no cues")?.start.as_seconds_f64();
    assert!(
        (1.5..=3.0).contains(&first),
        "the first cue starts at {first} s"
    );
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// One media file transcribes in its own time (#718), and a file without
/// sound gives no captions before whisper is ever asked.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE; recognition also PRISM_WHISPER and PRISM_WHISPER_MODEL"]
fn a_media_file_transcribes_in_its_own_time() -> TestResult {
    let ffmpeg = variable("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let ffprobe = variable("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?;
    let folder =
        std::env::temp_dir().join(format!("prism-media-transcription-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let work = folder.join("work");
    std::fs::create_dir_all(&work)?;
    let five = RationalTime::from_integer(5);

    // Picture only: nothing to recognise, and no whisper needed.
    let silent = folder.join("silent.mp4");
    let status = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x36:rate=25",
        ])
        .args(["-t", "1", "-pix_fmt", "yuv420p"])
        .arg(&silent)
        .status()?;
    assert!(status.success(), "could not prepare the silent file");
    let nobody = SequenceTranscriber::new(
        &ffmpeg,
        &ffprobe,
        WhisperTranscriber::new("/no/whisper", "/no/model.bin"),
    );
    let none = nobody.transcribe_media(&silent, five, "auto", &work, &ExportCancellation::new())?;
    assert!(none.is_empty());

    let (Some(whisper), Some(model)) = (variable("PRISM_WHISPER"), variable("PRISM_WHISPER_MODEL"))
    else {
        eprintln!("skipped recognition: PRISM_WHISPER and PRISM_WHISPER_MODEL are not set");
        return Ok(());
    };
    let spoken = folder.join("spoken.aiff");
    let said = Command::new("say")
        .arg("-o")
        .arg(&spoken)
        .arg("The quick brown fox jumps over the lazy dog.")
        .status();
    if !said.is_ok_and(|status| status.success()) {
        eprintln!("skipped recognition: the say command is unavailable");
        return Ok(());
    }
    // A second of silence, then the speech, in a 5 s file.
    let media = folder.join("speech.wav");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&spoken)
        .args([
            "-af",
            "adelay=1000,apad",
            "-t",
            "5",
            "-ar",
            "48000",
            "-ac",
            "1",
        ])
        .arg(&media)
        .status()?;
    assert!(status.success(), "could not prepare the speech");
    let transcriber =
        SequenceTranscriber::new(&ffmpeg, &ffprobe, WhisperTranscriber::new(&whisper, &model));
    let captions =
        transcriber.transcribe_media(&media, five, "auto", &work, &ExportCancellation::new())?;
    let text = captions
        .iter()
        .map(|caption| caption.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("fox") && text.contains("lazy dog"), "{text}");
    let first = captions.first().ok_or("no cues")?.start.as_seconds_f64();
    assert!(
        (0.5..=2.0).contains(&first),
        "the first cue starts at {first} s"
    );
    assert!(
        captions.iter().any(|caption| !caption.words.is_empty()),
        "word timing kept"
    );
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// Two voices taking turns are labelled as two speakers (#720).
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, PRISM_WHISPER, PRISM_WHISPER_MODEL and say"]
fn turns_between_two_voices_are_two_speakers() -> TestResult {
    let ffmpeg = variable("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let ffprobe = variable("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?;
    let (Some(whisper), Some(model)) = (variable("PRISM_WHISPER"), variable("PRISM_WHISPER_MODEL"))
    else {
        eprintln!("skipped: PRISM_WHISPER and PRISM_WHISPER_MODEL are not set");
        return Ok(());
    };
    let folder = std::env::temp_dir().join(format!("prism-speaker-turns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let work = folder.join("work");
    std::fs::create_dir_all(&work)?;
    let lines = [
        (
            "Daniel",
            "Good morning and welcome to the programme about rivers.",
        ),
        (
            "Samantha",
            "Thanks for having me, I have been looking forward to this.",
        ),
        (
            "Daniel",
            "Tell us how the flooding changed the valley last spring.",
        ),
    ];
    let mut command = Command::new(&ffmpeg);
    command.args(["-v", "error", "-y"]);
    for (index, (voice, line)) in lines.iter().enumerate() {
        let part = folder.join(format!("part{index}.aiff"));
        let said = Command::new("say")
            .args(["-v", voice, "-o"])
            .arg(&part)
            .arg(line)
            .status();
        if !said.is_ok_and(|status| status.success()) {
            eprintln!("skipped: the say command or the {voice} voice is unavailable");
            return Ok(());
        }
        command.arg("-i").arg(&part);
    }
    let media = folder.join("conversation.wav");
    let status = command
        .arg("-filter_complex")
        .arg(
            "[0:a]apad=pad_dur=1[a];[1:a]apad=pad_dur=1[b];[2:a]apad=pad_dur=1[c];\
             [a][b][c]concat=n=3:v=0:a=1[out]",
        )
        .args(["-map", "[out]", "-ac", "1", "-ar", "48000"])
        .arg(&media)
        .status()?;
    assert!(status.success(), "could not prepare the conversation");
    let transcriber =
        SequenceTranscriber::new(&ffmpeg, &ffprobe, WhisperTranscriber::new(&whisper, &model))
            .identifying_speakers(true);
    let captions = transcriber.transcribe_media(
        &media,
        RationalTime::from_integer(30),
        "auto",
        &work,
        &ExportCancellation::new(),
    )?;
    let said: Vec<(String, Option<String>)> = captions
        .iter()
        .map(|caption| (caption.text.to_lowercase(), caption.speaker.clone()))
        .collect();
    let speaker_of = |word: &str| {
        said.iter()
            .find(|(text, _)| text.contains(word))
            .and_then(|(_, speaker)| speaker.clone())
    };
    let (host, guest, again) = (
        speaker_of("rivers"),
        speaker_of("forward"),
        speaker_of("valley"),
    );
    assert!(host.is_some(), "{said:?}");
    assert_ne!(host, guest, "{said:?}");
    assert_eq!(host, again, "{said:?}");
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

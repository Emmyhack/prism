//! Opt-in check of `detect_clip_audio_kind` (`docs/QUESTIONS.md`,
//! "Automatic audio types"): speech, music, ambience and sound effects,
//! decoded for real, are each told apart. Speech comes from the system's
//! text-to-speech (`say`, on macOS); without it that part is skipped.

use prism_audio::AudioKind;
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::detect_clip_audio_kind;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Lines read aloud for the speech takes.
const LINES: &str = "Welcome back to the workshop. Today we are fitting the new \
    shelves in the kitchen, and I will show you how to find the studs, mark a \
    level line, and drill the pilot holes without splitting the wood. Take your \
    time with this part, because a crooked shelf is very hard to live with.";

/// Renders `source` (an `FFmpeg` lavfi audio graph) to a stereo WAV.
fn synthesize(ffmpeg: &Path, source: &str, output: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", source])
        .args(["-af", "aformat=channel_layouts=stereo:sample_rates=48000"])
        .args(["-c:a", "pcm_s16le"])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err(format!("ffmpeg could not make {}", output.display()).into());
    }
    Ok(())
}

/// Speech read by `voice`, as a stereo WAV; false when there is no `say`.
fn speech(ffmpeg: &Path, voice: &str, work: &Path, output: &Path) -> TestResult<bool> {
    let spoken = work.join(format!("{voice}.aiff"));
    let Ok(status) = Process::new("say")
        .args(["-v", voice, "-o"])
        .arg(&spoken)
        .arg(LINES)
        .status()
    else {
        return Ok(false);
    };
    if !status.success() {
        return Ok(false);
    }
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&spoken)
        .args(["-af", "aformat=channel_layouts=stereo:sample_rates=48000"])
        .args(["-c:a", "pcm_s16le"])
        .arg(output)
        .status()?;
    Ok(status.success())
}

/// How long each take's clip is, in seconds.
fn seconds(name: &str) -> i64 {
    match name {
        "slams.wav" => 4,
        "whoosh.wav" => 3,
        _ => 10,
    }
}

/// The takes: a file name, its graph (None for speech by that voice) and
/// what it holds.
fn takes() -> Vec<(&'static str, Option<String>, AudioKind)> {
    // A tune: a note every quarter second climbing a scale, with overtones,
    // over a held chord and a kick drum on the beat.
    let note = "220*pow(2\\,floor(mod(4*t\\,8))*2/12)";
    let tune = format!(
        "aevalsrc=0.2*sin(2*PI*{note}*t)+0.08*sin(4*PI*{note}*t)+0.04*sin(6*PI*{note}*t)\
         +0.06*sin(2*PI*110*t)+0.05*sin(2*PI*165*t)\
         +0.3*exp(-25*mod(t\\,0.5))*sin(2*PI*55*t):s=48000:d=12"
    );
    // A slower piece: long chords changing every two seconds.
    let root = "130.81*pow(2\\,floor(mod(t/2\\,4))*5/12)";
    let chords = format!(
        "aevalsrc=0.15*sin(2*PI*{root}*t)+0.1*sin(2*PI*{root}*1.26*t)\
         +0.1*sin(2*PI*{root}*1.5*t)+0.05*sin(4*PI*{root}*t):s=48000:d=12"
    );
    // A room: brown noise with a slow swell, and a faint distant hum of traffic.
    let bed = "anoisesrc=color=brown:amplitude=0.3:d=12:r=48000,volume='0.8+0.2*sin(2*PI*0.1*t)':eval=frame"
        .to_owned();
    let rain = "anoisesrc=color=pink:amplitude=0.15:d=12:r=48000".to_owned();
    // Effects: two door slams and a whoosh, with silence between.
    let slams = "aevalsrc=(gt(t\\,0.4)*exp(-18*(t-0.4))+gt(t\\,2.6)*exp(-14*(t-2.6)))\
                 *(random(0)-0.5)*0.9+gt(t\\,0.4)*0.4*exp(-30*(t-0.4))*sin(2*PI*70*t):s=48000:d=4"
        .to_owned();
    let whoosh = "aevalsrc=(random(0)-0.5)*0.6*exp(-pow((t-1.2)*3\\,2)):s=48000:d=3".to_owned();
    // Drums alone at 120 beats a minute: kick, snare and hi-hat.
    let drums = "aevalsrc=0.6*exp(-30*mod(t\\,1))*sin(2*PI*55*t)\
                 +0.4*exp(-25*mod(t+0.5\\,1))*(random(0)-0.5)\
                 +0.15*exp(-60*mod(t\\,0.25))*(random(1)-0.5):s=48000:d=12"
        .to_owned();
    vec![
        ("drums.wav", Some(drums), AudioKind::Music),
        ("tune.wav", Some(tune), AudioKind::Music),
        ("chords.wav", Some(chords), AudioKind::Music),
        ("room.wav", Some(bed), AudioKind::Ambience),
        ("rain.wav", Some(rain), AudioKind::Ambience),
        ("slams.wav", Some(slams), AudioKind::Effects),
        ("whoosh.wav", Some(whoosh), AudioKind::Effects),
        ("Samantha.wav", None, AudioKind::Dialogue),
        ("Daniel.wav", None, AudioKind::Dialogue),
        ("Fred.wav", None, AudioKind::Dialogue),
    ]
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn speech_music_ambience_and_effects_are_told_apart() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-audio-kind-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let mut project = Project::new("Audio kinds");
    let sequence_id = SequenceId::new();
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Main".to_owned(),
    }];
    let mut clips = Vec::new();
    for (name, source, kind) in takes() {
        let path = directory.join(name);
        if let Some(source) = source {
            synthesize(&ffmpeg, &source, &path)?;
        } else if !speech(&ffmpeg, name.trim_end_matches(".wav"), &directory, &path)? {
            continue;
        }
        let (media_id, track_id, id) = (MediaAssetId::new(), TrackId::new(), ClipId::new());
        commands.extend([
            Command::ImportMedia {
                id: media_id,
                source_path: path.to_string_lossy().into_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: prism_project::TrackKind::Audio,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::new(seconds(name), 1)?,
            },
        ]);
        clips.push((name, id, kind));
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    let mut wrong = Vec::new();
    for (name, clip, kind) in clips {
        let traits = detect_clip_audio_kind(tools, &project, sequence_id, clip, None)?
            .ok_or(format!("{name} was not heard"))?;
        println!("{name}: {traits:?} -> {:?}", traits.kind());
        if traits.kind() != kind {
            wrong.push(format!("{name} heard as {:?}: {traits:?}", traits.kind()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(
        detect_clip_audio_kind(tools, &project, sequence_id, ClipId::new(), None)?,
        None
    );
    fs::remove_dir_all(&directory)?;
    Ok(())
}

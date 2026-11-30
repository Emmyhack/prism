//! Opt-in Medium benchmark (brief section 8): a ten-minute 1080p sequence with
//! 50 clips on 4 video and 6 audio tracks, edited through the same
//! clone/transaction/atomic-save/undo path that Studio uses for every edit.
//!
//! The project structure, not media content, drives editing, undo and save
//! cost, so source paths are synthetic and never decoded.
//!
//! Run with:
//! `cargo test --release -p prism-persistence --test medium_benchmark -- --ignored --nocapture`

use prism_commands::{Command, CommandEngine, UndoRecord};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_persistence::{load, save_atomic};
use prism_project::{ClipTransform, Project, TrackKind};
use prism_timeline::RationalTime;
use std::time::{Duration, Instant};

const VIDEO_TRACKS: usize = 4;
const AUDIO_TRACKS: usize = 6;
const CLIPS_PER_TRACK: usize = 5;
const CLIP_SECONDS: i64 = 120;
const EDITS: usize = 200;
/// Studio's session history depth.
const HISTORY: usize = 50;

fn build_medium() -> Result<(Project, SequenceId), Box<dyn std::error::Error>> {
    let mut project = Project::new("Medium benchmark");
    let sequence_id = SequenceId::new();
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Medium".to_owned(),
    }];
    for index in 0..VIDEO_TRACKS + AUDIO_TRACKS {
        let kind = if index < VIDEO_TRACKS {
            TrackKind::Video
        } else {
            TrackKind::Audio
        };
        let track_id = TrackId::new();
        let media_id = MediaAssetId::new();
        commands.push(Command::ImportMedia {
            id: media_id,
            source_path: format!("/benchmark/medium/source-{index:02}.mp4"),
        });
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind,
        });
        for clip in 0..CLIPS_PER_TRACK {
            let start = i64::try_from(clip)? * CLIP_SECONDS;
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::from_integer(start),
                source_start: RationalTime::from_integer(start),
                source_duration: RationalTime::from_integer(CLIP_SECONDS),
            });
        }
    }
    CommandEngine::execute_transaction(&mut project, "Build Medium benchmark", commands)?;
    Ok((project, sequence_id))
}

/// One deterministic representative edit; never collides with neighbours.
fn edit(
    project: &Project,
    sequence_id: SequenceId,
    index: usize,
) -> Result<Command, Box<dyn std::error::Error>> {
    let sequence = &project.sequences[&sequence_id];
    let frame = RationalTime::new(1, 30)?;
    Ok(match index % 3 {
        0 => {
            let track = &sequence.tracks[index % sequence.tracks.len()];
            let clip = track.clips.last().ok_or("empty track")?;
            Command::MoveClip {
                sequence_id,
                track_id: track.id,
                clip_id: clip.id,
                timeline_start: clip.timeline_start.checked_add(frame)?,
            }
        }
        1 => {
            let track = &sequence.tracks[index % VIDEO_TRACKS];
            #[allow(clippy::cast_precision_loss)]
            let opacity = 0.5 + (index % 50) as f32 / 100.0;
            Command::SetClipTransform {
                sequence_id,
                track_id: track.id,
                clip_id: track.clips[0].id,
                transform: ClipTransform {
                    opacity,
                    ..ClipTransform::default()
                },
            }
        }
        _ => {
            let track = &sequence.tracks[index % sequence.tracks.len()];
            let clip = &track.clips[0];
            Command::TrimClip {
                sequence_id,
                track_id: track.id,
                clip_id: clip.id,
                timeline_start: clip.timeline_start,
                source_start: clip.source_start,
                source_duration: clip.source_duration.checked_sub(frame)?,
            }
        }
    })
}

fn summary(label: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let at = |quantile: usize| samples[(samples.len() - 1) * quantile / 100];
    eprintln!(
        "medium-benchmark {label}: n={} p50={:.3} ms p95={:.3} ms max={:.3} ms",
        samples.len(),
        at(50).as_secs_f64() * 1e3,
        at(95).as_secs_f64() * 1e3,
        at(100).as_secs_f64() * 1e3,
    );
}

/// Resident set size of this process in KiB, from `ps` (macOS and Linux).
fn resident_kib() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8(output.stdout).ok()?.trim().parse().ok()
}

#[test]
#[ignore = "benchmark; run explicitly in release mode with --nocapture"]
fn medium_benchmark_edit_undo_and_save_costs() -> Result<(), Box<dyn std::error::Error>> {
    let (mut project, sequence_id) = build_medium()?;
    let sequence = &project.sequences[&sequence_id];
    assert_eq!(sequence.tracks.len(), VIDEO_TRACKS + AUDIO_TRACKS);
    assert_eq!(
        sequence.tracks.iter().map(|t| t.clips.len()).sum::<usize>(),
        50
    );
    assert_eq!(sequence.duration()?, RationalTime::from_integer(600));

    let directory =
        std::env::temp_dir().join(format!("prism-medium-benchmark-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let path = directory.join("medium.prism");
    save_atomic(&project, &path)?;
    eprintln!(
        "medium-benchmark project file: {} bytes",
        std::fs::metadata(&path)?.len()
    );

    let resident_before = resident_kib();
    let mut history: Vec<UndoRecord> = Vec::new();
    let (mut transaction, mut save) = (Vec::new(), Vec::new());
    for index in 0..EDITS {
        let command = edit(&project, sequence_id, index)?;
        // Mirror Studio: clone, execute, then persist before publishing.
        let started = Instant::now();
        let mut updated = project.clone();
        let outcome = CommandEngine::execute_transaction(&mut updated, "Edit", vec![command])?;
        transaction.push(started.elapsed());
        let started = Instant::now();
        save_atomic(&updated, &path)?;
        save.push(started.elapsed());
        project = updated;
        history.push(outcome.undo);
        if history.len() > HISTORY {
            history.remove(0);
        }
    }
    let resident_after = resident_kib();

    // Project maps are ordered, so Debug output is a deterministic exact snapshot.
    let edited = format!("{project:?}");
    let (mut undo, mut redo_records, mut redo) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(record) = history.pop() {
        let started = Instant::now();
        redo_records.push(record.apply(&mut project)?);
        undo.push(started.elapsed());
    }
    while let Some(record) = redo_records.pop() {
        let started = Instant::now();
        history.push(record.apply(&mut project)?);
        redo.push(started.elapsed());
    }
    assert_eq!(
        format!("{project:?}"),
        edited,
        "50-step undo/redo must restore exact state"
    );

    let started = Instant::now();
    let reopened = load(&path)?;
    let open = started.elapsed();
    assert_eq!(
        format!("{:?}", reopened.sequences),
        format!("{:?}", project.sequences)
    );

    summary("clone+transaction", &mut transaction);
    summary("save_atomic", &mut save);
    summary("undo apply", &mut undo);
    summary("redo apply", &mut redo);
    eprintln!(
        "medium-benchmark project open: {:.3} ms",
        open.as_secs_f64() * 1e3
    );
    if let (Some(before), Some(after)) = (resident_before, resident_after) {
        eprintln!(
            "medium-benchmark resident growth with {HISTORY} undo records: {} KiB",
            after.saturating_sub(before)
        );
    }
    std::fs::remove_file(&path)?;
    std::fs::remove_dir(&directory)?;
    Ok(())
}

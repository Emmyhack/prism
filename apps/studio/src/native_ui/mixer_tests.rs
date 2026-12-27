//! Mixer checks run inside the offscreen workspace test, which owns the
//! egui test window.

use super::egui_ui::test_window::TestWindow;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::Command;
use prism_core::{ClipId, TrackId};
use prism_project::TrackKind;
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn audio_track(runtime: &NativeExportRuntime) -> TestResult<(usize, TrackId)> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .ok_or("missing sequence")?;
    sequence
        .tracks
        .iter()
        .enumerate()
        .find(|(_, track)| track.kind == TrackKind::Audio)
        .map(|(row, track)| (row, track.id))
        .ok_or_else(|| "missing audio track".into())
}

/// Ensures an audio track with one clip of the project's first media.
fn ensure_audio_clip(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult<ClipId> {
    let (sequence_id, media_id, track) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .map(|track| (track.id, track.clips.first().map(|clip| clip.id)));
        (
            sequence.id,
            *project.media.keys().next().ok_or("missing media")?,
            track,
        )
    };
    if let Some((_, Some(clip_id))) = track {
        return Ok(clip_id);
    }
    let track_id = if let Some((track_id, _)) = track {
        track_id
    } else {
        let track_id = TrackId::new();
        runtime.commit(
            ui,
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Audio,
            },
            "Add audio track",
        )?;
        track_id
    };
    let clip_id = ClipId::new();
    runtime.commit(
        ui,
        Command::InsertClip {
            sequence_id,
            track_id,
            id: clip_id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(4, 5)?,
        },
        "Add audio clip",
    )?;
    Ok(clip_id)
}

/// A Latch pass records a fader ride from the first touch, holds it after
/// release, and Stop commits it as one undoable edit.
fn record_a_latch_pass(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    (track_row, strip): (usize, i32),
    track_id: TrackId,
) -> TestResult {
    let points = |runtime: &NativeExportRuntime| -> TestResult<Vec<(i64, f32)>> {
        Ok(runtime
            .project
            .borrow()
            .as_ref()
            .ok_or("missing project")?
            .track_gain_keyframes(track_id)
            .iter()
            .map(|point| {
                (
                    point
                        .time
                        .to_ticks(1000, prism_timeline::RoundingMode::NearestTiesAway)
                        .unwrap_or(-1),
                    point.value,
                )
            })
            .collect())
    };
    let before = points(runtime)?;
    ui.invoke_mixer_action(strip, "automation-mode".into(), "Latch".into());
    let depth = runtime.undo.borrow().len();
    let play = |from: i64, to: i64| -> TestResult {
        for at in (from..=to).step_by(50) {
            runtime.playhead.set(RationalTime::new(at, 1000)?);
            runtime.sample_automation(ui);
        }
        Ok(())
    };
    runtime.playhead.set(RationalTime::ZERO);
    runtime.playing.set(true);
    runtime.begin_automation_passes(ui);
    play(0, 100)?;
    ui.invoke_mixer_action(strip, "touch".into(), "".into());
    ui.invoke_mixer_action(strip, "gain-live".into(), "-12".into());
    play(150, 250)?;
    ui.invoke_mixer_action(strip, "release".into(), "-12".into());
    play(300, 400)?;
    assert_eq!(mixer_row(ui, track_row)?.1.gain_db, "-12.0 dB");
    assert_eq!(points(runtime)?, before, "nothing is saved before Stop");
    runtime.stop_playback(ui);
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one edit");
    let written = points(runtime)?;
    let ride = 10_f32.powf(-12.0 / 20.0);
    assert_eq!(written.first().map(|(at, _)| *at), Some(100), "{written:?}");
    assert!(
        written
            .iter()
            .any(|(at, gain)| *at == 150 && (gain - ride).abs() < 1e-4),
        "{written:?}"
    );
    assert!(
        written
            .last()
            .is_some_and(|(at, gain)| *at == 400 && (gain - ride).abs() < 1e-4),
        "{written:?}"
    );
    runtime.apply_history(ui, false)?;
    assert_eq!(points(runtime)?, before);
    // Stopped, a fader release is one plain gain edit.
    ui.invoke_mixer_action(strip, "touch".into(), "".into());
    ui.invoke_mixer_action(strip, "gain-live".into(), "-3".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth,
        "dragging alone edits nothing"
    );
    ui.invoke_mixer_action(strip, "release".into(), "-3".into());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    runtime.apply_history(ui, false)?;
    ui.invoke_mixer_action(strip, "automation-mode".into(), "Read".into());
    Ok(())
}

/// Arming a strip and pressing Record captures the (simulated) input from
/// the playhead; Stop imports the take beside the project and overwrites it
/// onto the armed track as one undoable edit.
fn record_a_take(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    strip: i32,
    track_id: TrackId,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let media_before = runtime
        .project
        .borrow()
        .as_ref()
        .map_or(0, |p| p.media.len());
    ui.invoke_mixer_action(-1, "record".into(), "".into());
    assert!(ui.get_feedback().contains("Arm"), "nothing armed yet");
    assert!(!runtime.recording_input());
    ui.invoke_mixer_action(strip, "arm".into(), "".into());
    assert!(ui.record_armed().contains(&track_id));
    let start = RationalTime::new(1, 10)?;
    runtime.seek_time(ui, start);
    ui.invoke_mixer_action(-1, "record".into(), "".into());
    assert!(runtime.recording_input() && runtime.playing.get());
    assert_eq!(ui.get_input_recording().as_str(), "Recording 0:00");
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_millis(400) {
        runtime.poll(ui);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    ui.invoke_mixer_action(-1, "record".into(), "".into());
    let elapsed = began.elapsed().as_secs_f64();
    assert!(!runtime.recording_input() && !runtime.playing.get());
    assert!(ui.get_input_recording().is_empty());
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one edit");
    let (path, clip_start, length) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        assert_eq!(project.media.len(), media_before + 1);
        let take = project
            .media
            .values()
            .find(|media| media.source_path.contains("Recorded Audio"))
            .ok_or("no recorded media")?;
        let clip = project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.id == track_id)
            .flat_map(|track| &track.clips)
            .find(|clip| clip.media_id == take.id)
            .ok_or("the take is not on the armed track")?;
        (
            take.source_path.clone(),
            clip.timeline_start,
            clip.source_duration.as_seconds_f64(),
        )
    };
    assert_eq!(clip_start, start, "placed where recording began");
    assert!(
        length > 0.2 && length <= elapsed + 0.05,
        "{length} s recorded over {elapsed} s"
    );
    let bytes = std::fs::read(&path)?;
    assert_eq!(bytes.get(..4), Some(&b"RIFF"[..]));
    assert!(path.ends_with("Take 001.wav"), "{path}");
    runtime.apply_history(ui, false)?;
    assert_eq!(
        runtime
            .project
            .borrow()
            .as_ref()
            .map_or(0, |p| p.media.len()),
        media_before
    );
    ui.invoke_mixer_action(strip, "arm".into(), "".into());
    assert!(ui.record_armed().is_empty());
    std::fs::remove_file(&path)?;
    Ok(())
}

/// While playing, the strip reads its track's loudness, and the Loudness
/// panel shows that track when chosen, then the mix again.
fn read_track_loudness(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    (track_row, strip): (usize, i32),
) -> TestResult {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    // Momentary loudness needs 400 ms of audio.
    while !mixer_row(ui, track_row)?.1.loudness.momentary.is_finite() {
        if std::time::Instant::now() > deadline {
            return Err("the track's loudness never read".into());
        }
        runtime.poll(ui);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    ui.invoke_mixer_action(strip, "loudness-source".into(), "".into());
    let (_, row) = mixer_row(ui, track_row)?;
    assert!(row.loudness_source);
    runtime.poll(ui);
    let track = mixer_row(ui, track_row)?.1.loudness;
    assert_eq!(
        ui.master_loudness().map(f32::to_bits),
        [track.momentary, track.short_term, track.integrated].map(f32::to_bits),
        "the panel reads the track"
    );
    // Match moves the fader by the gap to the target in one edit.
    let depth = runtime.undo.borrow().len();
    ui.invoke_mixer_action(strip, "loudness-match".into(), "-14".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    assert!(ui.get_feedback().contains("LUFS") || ui.get_feedback().contains("limit"));
    runtime.apply_history(ui, false)?;
    ui.invoke_mixer_action(-1, "loudness-source".into(), "".into());
    assert!(!mixer_row(ui, track_row)?.1.loudness_source);
    runtime.poll(ui);
    let mix = ui.mix_loudness();
    assert_eq!(
        ui.master_loudness().map(f32::to_bits),
        [mix.momentary, mix.short_term, mix.integrated].map(f32::to_bits),
        "the panel reads the mix"
    );
    Ok(())
}

fn mixer_row(ui: &PrismStudio, track_row: usize) -> TestResult<(usize, super::MixerTrackItem)> {
    let rows = ui.get_mixer_tracks();
    (0..rows.row_count())
        .filter_map(|index| rows.row_data(index).map(|item| (index, item)))
        .find(|(_, item)| usize::try_from(item.track_index).ok() == Some(track_row))
        .ok_or_else(|| "missing mixer strip".into())
}

/// Exercises every mixer control through the UI and checks the project,
/// then undoes every edit it made so the surrounding test continues
/// unchanged.
#[allow(clippy::too_many_lines)]
pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    while_playing: &dyn Fn() -> TestResult,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let playhead = runtime.playhead.get();
    let clip_id = ensure_audio_clip(ui, runtime)?;
    exercise_clip_mixer(ui, runtime, clip_id)?;
    let (track_row, track_id) = audio_track(runtime)?;
    let (strip, _) = mixer_row(ui, track_row)?;
    let strip = i32::try_from(strip)?;
    let controls = |runtime: &NativeExportRuntime| -> TestResult<prism_project::TrackAudio> {
        Ok(runtime
            .project
            .borrow()
            .as_ref()
            .ok_or("missing project")?
            .track_audio(track_id))
    };

    ui.invoke_mixer_action(strip, "gain".into(), "-6.0206".into());
    assert!((controls(runtime)?.gain - 0.5).abs() < 1e-4);
    assert_eq!(mixer_row(ui, track_row)?.1.gain_db, "-6.0 dB");
    ui.invoke_mixer_action(strip, "gain-step".into(), "1".into());
    assert_eq!(mixer_row(ui, track_row)?.1.gain_db, "-5.0 dB");
    ui.invoke_mixer_action(strip, "pan".into(), "L50".into());
    ui.invoke_mixer_action(strip, "pan-step".into(), "0.1".into());
    assert!((controls(runtime)?.pan + 0.4).abs() < 1e-6);
    assert_eq!(mixer_row(ui, track_row)?.1.pan, "L40");
    ui.invoke_mixer_action(strip, "gain".into(), "+20".into());
    assert!(
        ui.get_feedback().contains("+12 dB"),
        "out-of-range gain is refused"
    );
    assert_eq!(mixer_row(ui, track_row)?.1.gain_db, "-5.0 dB");

    ui.invoke_mixer_action(strip, "stereo-width".into(), "150%".into());
    ui.invoke_mixer_action(strip, "polarity".into(), "".into());
    assert!((controls(runtime)?.stereo_width - 1.5).abs() < f32::EPSILON);
    assert!(mixer_row(ui, track_row)?.1.invert_polarity);
    ui.invoke_mixer_action(strip, "stereo-width".into(), "201".into());
    assert!(ui.get_feedback().contains("200%"));
    runtime.apply_history(ui, false)?;
    assert!(!mixer_row(ui, track_row)?.1.invert_polarity);
    runtime.apply_history(ui, false)?;
    assert!((controls(runtime)?.stereo_width - 1.0).abs() < f32::EPSILON);

    ui.invoke_mixer_action(strip, "limiter".into(), "-6".into());
    assert_eq!(mixer_row(ui, track_row)?.1.limiter_db, Some(-6.0));
    ui.invoke_mixer_action(strip, "limiter".into(), "-41".into());
    assert!(ui.get_feedback().contains("-40"));
    assert_eq!(controls(runtime)?.limiter_db, Some(-6.0));
    ui.invoke_mixer_action(strip, "limiter".into(), "off".into());
    assert_eq!(controls(runtime)?.limiter_db, None);

    ui.invoke_mixer_action(strip, "duck".into(), "".into());
    assert_eq!(
        controls(runtime)?.ducking,
        Some(prism_project::Ducking::default())
    );
    ui.invoke_mixer_action(strip, "duck-depth".into(), "18 dB".into());
    ui.invoke_mixer_action(strip, "duck-threshold".into(), "−50".into());
    let ducking = mixer_row(ui, track_row)?.1.ducking.ok_or("not ducking")?;
    assert!((ducking.depth_db - 18.0).abs() < f32::EPSILON);
    assert!((ducking.threshold_db + 50.0).abs() < f32::EPSILON);
    ui.invoke_mixer_action(strip, "duck-fade".into(), "5".into());
    assert!(
        ui.get_feedback().contains("2000"),
        "too short a fade is refused"
    );
    ui.invoke_mixer_action(strip, "voice".into(), "".into());
    assert!(mixer_row(ui, track_row)?.1.voice);
    assert_eq!(
        controls(runtime)?.ducking,
        None,
        "a voice track does not duck"
    );
    ui.invoke_mixer_action(strip, "voice".into(), "".into());
    assert!(!controls(runtime)?.voice);

    // Solo from the track header shows in both places.
    ui.invoke_track_action(i32::try_from(track_row)?, "solo".into());
    assert!(controls(runtime)?.solo);
    assert!(
        ui.get_tracks()
            .row_data(track_row)
            .ok_or("missing track row")?
            .solo
    );
    assert!(mixer_row(ui, track_row)?.1.solo);
    ui.invoke_mixer_action(strip, "solo".into(), String::new().into());
    assert!(!controls(runtime)?.solo);
    ui.invoke_mixer_action(strip, "mute".into(), String::new().into());
    assert!(mixer_row(ui, track_row)?.1.muted);
    ui.invoke_mixer_action(strip, "mute".into(), String::new().into());

    ui.invoke_mixer_action(-1, "gain".into(), "-3".into());
    assert_eq!(ui.get_master_gain_db(), "-3.0 dB");
    runtime.apply_history(ui, false)?;
    assert_eq!(
        ui.get_master_gain_db(),
        "+0.0 dB",
        "undo restores master gain"
    );

    // Fades from the inspector.
    let index = {
        let project = runtime.project.borrow();
        project
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .and_then(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .position(|clip| clip.id == clip_id)
            })
            .ok_or("missing clip")?
    };
    ui.set_selected_clip_index(i32::try_from(index)?);
    runtime.update_inspector(ui);
    assert!(ui.get_selected_is_audio());
    ui.set_clip_fade_in("1/10".into());
    ui.set_clip_fade_out("1/4".into());
    ui.invoke_command_invoked("timeline.apply_fades".into());
    let fades = runtime
        .project
        .borrow()
        .as_ref()
        .ok_or("missing project")?
        .clip_fades(clip_id);
    assert_eq!(fades.fade_in, RationalTime::new(1, 10)?);
    assert_eq!(fades.fade_out, RationalTime::new(1, 4)?);
    let row = ui
        .get_timeline_clips()
        .row_data(index)
        .ok_or("missing timeline audio clip")?;
    assert!(row.fade_ratios[0] > 0.0);
    assert!((row.fade_ratios[1] / row.fade_ratios[0] - 2.5).abs() < 1e-5);
    let clip_index = i32::try_from(index)?;
    runtime.change_audio_transition(ui, clip_index, true, super::mixer::FadeEdit::Resize(1.0))?;
    let resized = ui
        .get_timeline_clips()
        .row_data(index)
        .ok_or("missing resized audio clip")?;
    assert!((resized.fade_ratios[0] - row.fade_ratios[0]).abs() < f32::EPSILON);
    assert!(resized.fade_ratios[1] > row.fade_ratios[1]);
    runtime.apply_history(ui, false)?;
    ui.set_selected_clip_index(clip_index);
    runtime.handle("timeline.remove_audio_fade_in", ui)?;
    let remaining = ui
        .get_timeline_clips()
        .row_data(index)
        .ok_or("missing timeline audio clip")?;
    assert!(remaining.fade_ratios[0] <= f32::EPSILON);
    assert!((remaining.fade_ratios[1] - row.fade_ratios[1]).abs() < f32::EPSILON);
    create_fade_with_pointer(ui, window, index, remaining.fade_ratios[1])?;
    runtime.apply_history(ui, false)?;
    runtime.apply_history(ui, false)?;
    let restored = ui
        .get_timeline_clips()
        .row_data(index)
        .ok_or("missing restored audio clip")?;
    assert!((restored.fade_ratios[0] - row.fade_ratios[0]).abs() < f32::EPSILON);
    ui.set_selected_clip_index(i32::try_from(index)?);

    runtime.update_inspector(ui);
    assert_eq!(ui.get_clip_fade_out(), "1/4");
    super::effects_ui_tests::audio_effects(ui, runtime, clip_id)?;
    super::effects_ui_tests::plugin_effects(ui, runtime, clip_id)?;
    ui.set_selected_clip_index(i32::try_from(index)?);
    super::effects_ui_tests::own_presets(ui, runtime, clip_id)?;
    super::sound_ui::runtime_tests::exercise(ui, runtime, clip_id)?;
    super::sound_ui::runtime_tests::match_loudness(ui, runtime, clip_id)?;
    super::sound_ui::runtime_tests::find_hum(ui, runtime, clip_id)?;
    super::sound_ui::runtime_tests::auto_tag(ui, runtime, clip_id)?;

    record_a_latch_pass(ui, runtime, (track_row, strip), track_id)?;
    record_a_take(ui, runtime, strip, track_id)?;

    // Meters move while the mix plays (simulated device in tests).
    ui.set_selected_clip_index(-1);
    runtime.seek_time(ui, RationalTime::ZERO);
    runtime.handle("playback.play_pause", ui)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        runtime.poll(ui);
        let track_level = ui
            .get_tracks()
            .row_data(track_row)
            .map_or(0.0, |row| row.level);
        if ui.get_master_level() > 0.0
            && track_level > 0.0
            && mixer_row(ui, track_row)?.1.hold > 0.0
        {
            break;
        }
        if std::time::Instant::now() > deadline {
            return Err("meters never moved while playing".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The Audio Meters panel shows each channel; the track is panned 40% left.
    // Compare the highest readings over a quarter second, not one instant.
    let (mut left, mut right) = (0.0_f32, 0.0_f32);
    let sampling = std::time::Instant::now();
    while sampling.elapsed() < std::time::Duration::from_millis(250) {
        runtime.poll(ui);
        left = left.max(ui.get_master_level_left());
        right = right.max(ui.get_master_level_right());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        left > 0.0 && right > 0.0,
        "both channels move: {left} {right}"
    );
    assert!(
        left > right,
        "panned left reads louder on the left: {left} {right}"
    );
    read_track_loudness(ui, runtime, (track_row, strip))?;
    while_playing()?;
    runtime.handle("playback.play_pause", ui)?;
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    runtime.seek_time(ui, playhead);
    Ok(())
}

fn exercise_clip_mixer(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    clip_id: ClipId,
) -> TestResult {
    let (start, end) = {
        let project = runtime.project.borrow();
        let clip = project
            .as_ref()
            .and_then(|project| {
                project
                    .sequences
                    .values()
                    .next()?
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .find(|clip| clip.id == clip_id)
            })
            .ok_or("missing mixer clip")?;
        (clip.timeline_start, clip.timeline_end()?)
    };
    let target = |time| {
        runtime.project.borrow().as_ref().and_then(|project| {
            super::clip_mixer::rows(project, time)
                .into_iter()
                .filter_map(|row| row.clip)
                .find(|clip| clip.id == clip_id)
        })
    };
    assert!(target(end).is_none());
    let original = target(start).ok_or("no clip at playhead")?;
    assert_eq!(original.time, RationalTime::ZERO);
    let depth = runtime.undo.borrow().len();
    runtime.commit(ui, original.command(0.5), "Set clip gain")?;
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    let edited = target(start).ok_or("missing edited clip")?;
    assert!(edited.keyed);
    assert!((edited.gain - 0.5).abs() < f32::EPSILON);
    {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        let selected = prism_commands::ClipRef {
            clip_id,
            track_id: project
                .sequences
                .values()
                .next()
                .and_then(|sequence| {
                    sequence
                        .tracks
                        .iter()
                        .find(|track| track.clips.iter().any(|clip| clip.id == clip_id))
                })
                .ok_or("missing selected clip track")?
                .id,
        };
        let from_properties = super::clip_mixer::selected_target(project, selected, start)
            .ok_or("missing selected clip gain")?;
        assert!(from_properties.keyed);
        assert!((from_properties.gain - edited.gain).abs() < f32::EPSILON);
        assert!(super::clip_mixer::selected_target(project, selected, end).is_none());
    }
    runtime.commit(ui, edited.delete_command(), "Remove clip gain keyframe")?;
    assert!(!target(start).ok_or("missing clip after deletion")?.keyed);
    runtime.apply_history(ui, false)?;
    assert!(target(start).ok_or("missing clip after undo")?.keyed);
    runtime.apply_history(ui, false)?;
    assert!(
        (target(start).ok_or("missing restored clip")?.gain - original.gain).abs() < f32::EPSILON
    );
    Ok(())
}

fn create_fade_with_pointer(
    ui: &PrismStudio,
    window: &TestWindow,
    index: usize,
    fade_out: f32,
) -> TestResult {
    ui.set_active_workspace("EDIT".into());
    ui.set_active_tool("V".into());
    window.draw("AUDIO_FADE_HANDLE")?;
    let probe = window.probe();
    let handle = probe
        .empty_fade_in_handle
        .ok_or("missing empty fade handle")?
        .center();
    let clip = probe
        .clips
        .get(index)
        .and_then(|rect| *rect)
        .ok_or("missing clip bounds")?;
    window.drag(handle, handle + egui::vec2(clip.width() / 4.0, 0.0))?;
    let row = ui
        .get_timeline_clips()
        .row_data(index)
        .ok_or("missing audio clip after drag")?;
    assert!(row.fade_ratios[0] > 0.0, "drag creates fade in");
    assert!((row.fade_ratios[1] - fade_out).abs() < f32::EPSILON);
    Ok(())
}

//! The podcast and montage projects from `docs/development/DOGFOOD.md`,
//! done through Studio's UI with stand-in media. Like the talking-head
//! journey they run inside the offscreen workspace test when
//! `PRISM_JOURNEYS=all`.

use super::PrismStudio;
use super::journey_tests::{
    TestResult, clip_at, export, fresh_session, key, make, probe_seconds, run, seconds, select,
    sequence_seconds, tools,
};
use super::toolkit::Model;
use prism_timeline::RationalTime;
use std::time::{Duration, Instant};

fn strip(ui: &PrismStudio, name: &str) -> TestResult<i32> {
    let index = ui
        .get_mixer_tracks()
        .iter()
        .position(|strip| strip.name == name)
        .ok_or_else(|| format!("no {name} strip in the Mixer"))?;
    Ok(i32::try_from(index)?)
}

fn track_row(ui: &PrismStudio, name: &str) -> TestResult<i32> {
    let index = ui
        .get_tracks()
        .iter()
        .position(|track| track.name == name)
        .ok_or_else(|| format!("no track {name}"))?;
    Ok(i32::try_from(index)?)
}

/// Two speakers on separate tracks: line them up, check each with solo and
/// mute, pan them apart, cut dead air from both in sync, fade the cuts, match
/// levels, and export.
#[allow(clippy::too_many_lines)]
pub(super) fn podcast(ui: &PrismStudio) -> TestResult {
    let Some((ffmpeg, ffprobe, folder)) = tools("podcast")? else {
        return Ok(());
    };
    let voice = |hz: u32, phase: f32| {
        format!(
            "aevalsrc=0.3*sin(2*PI*{hz}*t)*(0.5+0.5*sin(2*PI*3*t+{phase}))*gt(sin(2*PI*0.15*t+{phase})\\,-0.4):s=48000:d=60"
        )
    };
    let host = make(
        &folder,
        &ffmpeg,
        "host.wav",
        &["-f", "lavfi", "-i", &voice(120, 0.0)],
    )?;
    let guest = make(
        &folder,
        &ffmpeg,
        "guest.wav",
        &["-f", "lavfi", "-i", &voice(210, 2.5), "-af", "volume=0.4"],
    )?;
    let project_path = folder.join("Podcast.prism");
    let runtime = fresh_session(ui);

    // 1. Import both recordings; they land one after the other on A1.
    runtime.import_paths(ui, &[host, guest], |_| Some(project_path.clone()))?;
    ui.set_active_workspace("EDIT".into());
    assert!(
        (sequence_seconds(&runtime) - 120.0).abs() < 0.1,
        "{}",
        sequence_seconds(&runtime)
    );

    // 2. The guest goes to its own track, lined up with the host at 0 s.
    select(ui, clip_at(&runtime, "A1", seconds(90))?);
    run(ui, "timeline.clip_track_down")?;
    select(ui, clip_at(&runtime, "A2", seconds(90))?);
    ui.set_clip_start("0".into());
    run(ui, "timeline.apply_timing")?;
    assert!(
        (sequence_seconds(&runtime) - 60.0).abs() < 0.1,
        "both voices from 0 s"
    );

    // 3. Solo and mute each voice from the track headers; pan them apart.
    let a1 = track_row(ui, "A1")?;
    let a2 = track_row(ui, "A2")?;
    ui.invoke_track_action(a1, "solo".into());
    assert!(
        ui.get_mixer_tracks()
            .row_data(usize::try_from(strip(ui, "A1")?)?)
            .is_some_and(|row| row.solo)
    );
    ui.invoke_track_action(a1, "solo".into());
    ui.invoke_track_action(a2, "mute".into());
    ui.invoke_track_action(a2, "mute".into());
    ui.invoke_mixer_action(strip(ui, "A1")?, "pan".into(), "L20".into());
    ui.invoke_mixer_action(strip(ui, "A2")?, "pan".into(), "R20".into());
    assert!(
        ui.get_mixer_tracks().iter().any(|row| row.pan == "R20"),
        "{}",
        ui.get_feedback()
    );

    // 4. Cut 5 s of dead air from both tracks in sync: Add Edit to All Tracks
    //    at 20 s and 25 s, select both middle pieces, ripple delete.
    for at in [20, 25] {
        runtime.seek_time(ui, seconds(at));
        if !ui.invoke_edit_shortcut("k".into(), true, true, false) {
            return Err(
                format!("Add Edit to All Tracks did nothing: {}", ui.get_feedback()).into(),
            );
        }
    }
    select(ui, clip_at(&runtime, "A1", seconds(22))?);
    ui.invoke_clip_extend_selected(clip_at(&runtime, "A2", seconds(22))?);
    run(ui, "timeline.ripple_delete")?;
    assert!(
        (sequence_seconds(&runtime) - 55.0).abs() < 0.1,
        "both tracks closed up: {}",
        sequence_seconds(&runtime)
    );
    let host_after = clip_at(&runtime, "A1", seconds(21))?;
    let guest_after = clip_at(&runtime, "A2", seconds(21))?;
    assert_ne!(host_after, guest_after);

    // 5. Short fades either side of the cut, and match the guest's level.
    for (track, at) in [("A1", 19), ("A1", 21), ("A2", 19), ("A2", 21)] {
        select(ui, clip_at(&runtime, track, seconds(at))?);
        ui.set_clip_fade_in(if at > 20 { "1/20" } else { "0" }.into());
        ui.set_clip_fade_out(if at < 20 { "1/20" } else { "0" }.into());
        run(ui, "timeline.apply_fades")?;
    }
    match_guest(ui, &runtime, (&ffmpeg, &ffprobe))?;
    no_hum(ui, &runtime)?;
    auto_tag(ui, &runtime)?;
    enhance_host(ui, &runtime)?;
    ui.invoke_mixer_action(strip(ui, "A2")?, "gain".into(), "+6".into());
    assert!(
        ui.get_mixer_tracks()
            .iter()
            .any(|row| row.gain_db == "+6.0 dB")
    );
    // A high-pass insert on the guest's track, from its Mixer strip; the
    // export below plays the track through it.
    let depth = runtime.undo.borrow().len();
    ui.invoke_mixer_action(strip(ui, "A2")?, "insert-add".into(), "0".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    assert!(
        ui.get_mixer_tracks().iter().any(|row| row.inserts
            == [prism_project::AudioEffect::new(
                prism_project::AudioEffectKind::HighPass { cutoff_hz: 80.0 }
            )]),
        "the strip shows its insert"
    );

    // 6. Export: an audio-only programme.
    let output = folder.join("Podcast.mp4");
    export(ui, &runtime, &output)?;
    let audio = probe_seconds(&ffprobe, &output, "a:0")?;
    assert!((audio - 55.0).abs() < 0.1, "audio {audio}s");
    runtime.autosave_scheduler.borrow_mut().take();
    drop(runtime);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// Matches the guest's clip after the cut to -20 LUFS from the Sound
/// panel; measured again on its own, it plays there.
fn match_guest(
    ui: &PrismStudio,
    runtime: &super::NativeExportRuntime,
    tools: (&std::path::Path, &std::path::Path),
) -> TestResult {
    select(ui, clip_at(runtime, "A2", seconds(21))?);
    let (sequence, clip) = runtime
        .selected_audio_clip(ui)
        .ok_or("the guest clip is not selected")?;
    run(ui, "sound.match_lufs.-20")?;
    run(ui, "sound.match")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while ui.sound_match_text().as_str() == super::sound_ui::match_loudness::MATCHING {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err("matching never finished".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        ui.sound_match_text().as_str(),
        "Matched 1 clip to -20.0 LUFS"
    );
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let lufs = prism_export::measure_clip_loudness(tools, project, sequence, clip.clip_id, None)?
        .ok_or("the guest clip measured silent")?;
    assert!((lufs + 20.0).abs() < 0.5, "matched to {lufs} LUFS");
    Ok(())
}

/// Auto Tag listens to both selected speakers (still selected from Find
/// Hum) and types them in one undoable step. Their voices are held tones,
/// so they are heard as music.
fn auto_tag(ui: &PrismStudio, runtime: &super::NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    run(ui, "sound.auto_tag")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while ui.sound_tag_text().as_str() == super::sound_ui::auto_tag::TAGGING {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err("auto tagging never finished".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(ui.sound_tag_text().as_str(), "Tagged 2 clips: 2 Music");
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo");
    runtime.apply_history(ui, false)?;
    runtime.redo.borrow_mut().clear();
    ui.set_sound_tag_text("".into());
    Ok(())
}

/// The host's clip after the cut, typed Dialogue, gets Enhance Speech from
/// the Sound panel; the export below plays it through the effect.
fn enhance_host(ui: &PrismStudio, runtime: &super::NativeExportRuntime) -> TestResult {
    let host = clip_at(runtime, "A1", seconds(21))?;
    select(ui, host);
    let (_, clip) = runtime
        .selected_audio_clip(ui)
        .ok_or("the host clip is not selected")?;
    run(ui, "sound.type.dialogue")?;
    run(ui, "sound.on.enhance")?;
    run(ui, "sound.set.enhance.8")?;
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    assert_eq!(
        project
            .clip_audio_effects(clip.clip_id)
            .iter()
            .map(|effect| effect.kind)
            .collect::<Vec<_>>(),
        [prism_project::AudioEffectKind::EnhanceSpeech { amount: 80.0 }]
    );
    Ok(())
}

/// Find Hum hears none in either speaker, though the host's voice sits on
/// 120 Hz, a 60 Hz harmonic: one line alone is not hum.
fn no_hum(ui: &PrismStudio, runtime: &super::NativeExportRuntime) -> TestResult {
    select(ui, clip_at(runtime, "A1", seconds(21))?);
    let guest = clip_at(runtime, "A2", seconds(21))?;
    assert!(super::selection::toggle(
        ui,
        runtime.project.borrow().as_ref(),
        guest
    ));
    run(ui, "sound.find_hum")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while ui.sound_hum_text().as_str() == super::sound_ui::find_hum::FINDING {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err("finding hum never finished".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(ui.sound_hum_text().as_str(), "No hum to remove");
    Ok(())
}

/// Waits until the Source monitor has loaded the selected media.
fn wait_for_source(ui: &PrismStudio, runtime: &super::NativeExportRuntime) -> TestResult {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ui.get_source_ready() {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err(format!(
                "the Source monitor never loaded: {}",
                ui.get_source_detail()
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Many short clips and stills cut to music: beat markers, source insert
/// and overwrite, slip and slide, duplicate and copy/paste, a transform on
/// several clips at once, a dissolve, a still fading in, music fades, export.
#[allow(clippy::too_many_lines)]
pub(super) fn montage(ui: &PrismStudio) -> TestResult {
    let Some((ffmpeg, ffprobe, folder)) = tools("montage")? else {
        return Ok(());
    };
    let mut files = Vec::new();
    for index in 1..=6 {
        let filter = format!(
            "testsrc2=size=1280x720:rate=30:duration=4,hue=h={}",
            index * 50
        );
        files.push(make(
            &folder,
            &ffmpeg,
            &format!("clip-{index}.mp4"),
            &[
                "-f", "lavfi", "-i", &filter, "-c:v", "libx264", "-pix_fmt", "yuv420p",
            ],
        )?);
    }
    for index in 1..=2 {
        files.push(make(
            &folder,
            &ffmpeg,
            &format!("photo-{index}.jpg"),
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("color=c=0x{index}04080:size=1280x720:duration=1"),
                "-frames:v",
                "1",
            ],
        )?);
    }
    let music = make(
        &folder,
        &ffmpeg,
        "music.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.25*sin(2*PI*220*t)+0.5*exp(-20*mod(t\\,0.5))*sin(2*PI*60*t):s=48000:d=40",
        ],
    )?;
    let project_path = folder.join("Montage.prism");
    let runtime = fresh_session(ui);

    // 1. Import four clips and two photos (V1: 4 s each, photos 5 s each).
    let mut first = files[..4].to_vec();
    first.extend_from_slice(&files[6..8]);
    runtime.import_paths(ui, &first, |_| Some(project_path.clone()))?;
    ui.set_active_workspace("EDIT".into());
    assert!(
        (sequence_seconds(&runtime) - 26.0).abs() < 0.1,
        "{}",
        sequence_seconds(&runtime)
    );

    // 2. Music under everything: move it to 0 s, trim it to the picture, fade it.
    runtime.import_paths(ui, std::slice::from_ref(&music), |_| None)?;
    select(ui, clip_at(&runtime, "A1", seconds(30))?);
    ui.set_clip_start("0".into());
    ui.set_clip_duration("26".into());
    run(ui, "timeline.apply_timing")?;
    select(ui, clip_at(&runtime, "A1", seconds(1))?);
    ui.set_clip_fade_in("1".into());
    ui.set_clip_fade_out("2".into());
    run(ui, "timeline.apply_fades")?;
    assert!((sequence_seconds(&runtime) - 26.0).abs() < 0.1);

    // 3. Markers on the beats: deselect the music first, so M marks the
    //    sequence rather than the selected clip.
    select(ui, -1);
    for beat in [2, 4, 6] {
        runtime.seek_time(ui, seconds(beat));
        key(ui, "m", false)?;
    }
    assert_eq!(ui.get_timeline_markers().row_count(), 3);

    // 4. Load clip 5 in the Source monitor, mark 1-3 s, insert it at 4 s.
    runtime.import_paths(ui, &files[4..6], |_| None)?;
    let undo_import = sequence_seconds(&runtime);
    for _ in 0..2 {
        // Imports append; take clips 5 and 6 back off the timeline.
        select(ui, clip_at(&runtime, "V1", seconds(27))?);
        run(ui, "timeline.ripple_delete")?;
    }
    assert!(
        (sequence_seconds(&runtime) - 26.0).abs() < 0.1,
        "from {undo_import}"
    );
    let clip5 = ui
        .get_media_cards()
        .iter()
        .find(|card| card.name == "clip-5.mp4")
        .map(|card| card.index)
        .ok_or_else(|| {
            format!(
                "clip-5 is not in the Project panel: {:?} (filter {}, search {:?}, media {})",
                ui.get_media_cards()
                    .iter()
                    .map(|card| card.name.to_string())
                    .collect::<Vec<_>>(),
                ui.get_media_filter(),
                ui.get_search(),
                ui.get_media_count()
            )
        })?;
    ui.invoke_media_selected(clip5);
    wait_for_source(ui, &runtime)?;
    ui.invoke_source_seek(0.25);
    run(ui, "source.mark_in")?;
    ui.invoke_source_seek(0.75);
    run(ui, "source.mark_out")?;
    // Listen to the marked range: Source playback runs from In and stops by
    // itself at Out, and Program playback stops it.
    ui.invoke_source_seek(0.0);
    run(ui, "source.play_pause")?;
    assert!(ui.get_source_playing());
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui.get_source_playing() {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err(format!(
                "Source playback never reached Out: {}",
                ui.get_source_timecode()
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        (runtime.source_position.get().as_seconds_f64() - 3.0).abs() < 0.2,
        "stopped at Out: {}",
        runtime.source_position.get().as_seconds_f64()
    );
    assert!(ui.get_has_source_frame());
    run(ui, "source.play_pause")?;
    assert!(ui.get_source_playing(), "plays again from In");
    run(ui, "playback.play_pause")?;
    assert!(
        !ui.get_source_playing(),
        "Program playback stops the Source"
    );
    run(ui, "playback.play_pause")?;
    runtime.seek_time(ui, seconds(4));
    run(ui, "source.insert")?;
    assert!(
        (sequence_seconds(&runtime) - 28.0).abs() < 0.1,
        "insert added 2 s: {} (in {} out {} range {} feedback {:?} clips {})",
        sequence_seconds(&runtime),
        ui.get_source_in_label(),
        ui.get_source_out_label(),
        ui.get_source_range_label(),
        ui.get_feedback(),
        ui.get_timeline_clips().row_count()
    );
    // Overwrite clip 6's first second at 10 s: the length stays the same.
    let clip6 = ui
        .get_media_cards()
        .iter()
        .find(|card| card.name == "clip-6.mp4")
        .map(|card| card.index)
        .ok_or("clip-6 is not in the Project panel")?;
    ui.invoke_media_selected(clip6);
    wait_for_source(ui, &runtime)?;
    ui.invoke_source_seek(0.0);
    run(ui, "source.mark_in")?;
    ui.invoke_source_seek(0.25);
    run(ui, "source.mark_out")?;
    runtime.seek_time(ui, seconds(10));
    run(ui, "source.overwrite")?;
    assert!((sequence_seconds(&runtime) - 28.0).abs() < 0.1);

    // 5. Slip the first clip and slide the second by a frame.
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    run(ui, "timeline.slip_right")?;
    select(ui, clip_at(&runtime, "V1", RationalTime::new(9, 2)?)?);
    run(ui, "timeline.slide_right")?;

    // 6. Duplicate one clip; copy another and paste it at the end.
    let before = ui.get_timeline_clips().row_count();
    select(ui, clip_at(&runtime, "V1", seconds(7))?);
    run(ui, "timeline.duplicate")?;
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    key(ui, "c", true)?;
    let end = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .ok_or("missing duration")?;
    runtime.seek_time(ui, end);
    key(ui, "v", true)?;
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        before + 2,
        "{}",
        ui.get_feedback()
    );

    // 7. Two clips selected and scaled together; a dissolve between them.
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    ui.invoke_clip_extend_selected(clip_at(&runtime, "V1", RationalTime::new(9, 2)?)?);
    ui.set_clip_transform_scale_x("1.1".into());
    ui.set_clip_transform_scale_y("1.1".into());
    run(ui, "timeline.apply_transform")?;
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    run(ui, "timeline.toggle_dissolve")?;

    // 8. The first photo fades in with opacity keyframes.
    let photo = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            let sequence = project.sequences.values().next()?;
            let photo = project
                .media
                .values()
                .find(|asset| asset.source_path.ends_with("photo-1.jpg"))?;
            sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|clip| clip.media_id == photo.id)
                .map(|clip| clip.timeline_start)
        })
        .ok_or("photo-1 is not on the timeline")?;
    select(ui, clip_at(&runtime, "V1", photo.checked_add(seconds(1))?)?);
    ui.set_keyframe_property("opacity".into());
    for (time, value) in [("0", "0"), ("1", "1")] {
        ui.set_keyframe_time(time.into());
        ui.set_keyframe_value(value.into());
        run(ui, "timeline.set_keyframe")?;
    }

    // 9. Export and check the file against the timeline.
    let length = sequence_seconds(&runtime);
    let output = folder.join("Montage.mp4");
    export(ui, &runtime, &output)?;
    let video = probe_seconds(&ffprobe, &output, "v:0")?;
    assert!(
        (video - length).abs() < 0.1,
        "video {video}s vs timeline {length}s"
    );
    runtime.autosave_scheduler.borrow_mut().take();
    drop(runtime);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

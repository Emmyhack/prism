//! A tester's whole edit, done through Studio's UI the way a person would:
//! the talking-head project from `docs/development/DOGFOOD.md` with stand-in
//! media, from import to a checked export. It runs inside the offscreen
//! workspace test (which owns the egui test window) when `PRISM_JOURNEYS`
//! is `smoke` (this journey only) or `all`; `PRISM_FFMPEG` must have libx264
//! and libx265.

use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio, bind_editor_callbacks, track_layout};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(super) fn seconds(value: i64) -> RationalTime {
    RationalTime::from_integer(value)
}

/// Generates the stand-in media: a 4 s H.265 intro, a 20 s H.264 main take
/// with voice-like audio, a 4 s H.265 outro, a 30 s music bed and a logo.
/// Runs `ffmpeg` with `args` to write `folder/name`.
pub(super) fn make(folder: &Path, ffmpeg: &Path, name: &str, args: &[&str]) -> TestResult<PathBuf> {
    let path = folder.join(name);
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err(format!("could not generate {name}").into());
    }
    Ok(path)
}

/// Whether journey `label` runs: `PRISM_JOURNEYS=all` runs every journey
/// (the nightly workflow), `smoke` only the talking-head one (CI on push),
/// and anything else none (a quick local `cargo test`).
fn journey_enabled(label: &str) -> bool {
    match std::env::var("PRISM_JOURNEYS").as_deref() {
        Ok("all") => true,
        Ok("smoke") => label == "journey",
        _ => false,
    }
}

/// The `ffmpeg` and `ffprobe` paths and a new scratch folder, or `None` when
/// this journey is not enabled (see `journey_enabled`).
pub(super) fn tools(label: &str) -> TestResult<Option<(PathBuf, PathBuf, PathBuf)>> {
    if !journey_enabled(label) {
        return Ok(None);
    }
    let ffmpeg =
        std::env::var_os("PRISM_FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
    let ffprobe =
        std::env::var_os("PRISM_FFPROBE").map_or_else(|| PathBuf::from("ffprobe"), PathBuf::from);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let folder = std::env::temp_dir().join(format!("prism-{label}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    Ok(Some((ffmpeg, ffprobe, folder)))
}

/// A fresh Studio session with no project, as after launch.
pub(super) fn fresh_session(ui: &PrismStudio) -> Rc<NativeExportRuntime> {
    let runtime = Rc::new(NativeExportRuntime::new(None, None));
    bind_editor_callbacks(ui, &runtime);
    ui.set_has_project(false);
    ui.set_selected_clip_index(-1);
    ui.set_selected_clips("".into());
    ui.set_track_targets("".into());
    ui.set_active_workspace("IMPORT".into());
    runtime
}

/// Exports 1080p H.264 to `output` from the Export workspace and waits.
pub(super) fn export(ui: &PrismStudio, runtime: &NativeExportRuntime, output: &Path) -> TestResult {
    export_with_preset(ui, runtime, output, 0)
}

/// Exports with Export preset `preset` (0 1080p, 1 4K, 2 vertical, 3 square).
pub(super) fn export_with_preset(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    output: &Path,
    preset: i32,
) -> TestResult {
    ui.set_export_output(output.display().to_string().into());
    ui.set_export_preset_index(preset);
    ui.set_active_workspace("EXPORT".into());
    ui.set_export_status("READY".into());
    ui.set_feedback("".into());
    ui.invoke_command_invoked("export.queue".into());
    if ui.get_export_status() == "READY" {
        return Err(format!(
            "export did not start: {} {}",
            ui.get_feedback(),
            ui.get_export_preflight()
        )
        .into());
    }
    let deadline = Instant::now() + Duration::from_secs(600);
    while ui.get_export_status() != "COMPLETED" {
        runtime.poll(ui);
        if ui.get_export_status() == "FAILED" || Instant::now() > deadline {
            return Err(format!(
                "export {}: {}",
                ui.get_export_status(),
                ui.get_export_error()
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn media(folder: &Path, ffmpeg: &Path) -> TestResult<Vec<PathBuf>> {
    let make = |name: &str, args: &[&str]| make(folder, ffmpeg, name, args);
    let hevc = [
        "-c:v",
        "libx265",
        "-tag:v",
        "hvc1",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
    ];
    let intro = make(
        "intro.mp4",
        &[
            &[
                "-f",
                "lavfi",
                "-i",
                "smptehdbars=size=1280x720:rate=30:duration=4",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=523:sample_rate=48000:duration=4",
            ][..],
            &hevc[..],
        ]
        .concat(),
    )?;
    let main = make(
        "main.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=30:duration=20",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.3*sin(2*PI*140*t)*(0.5+0.5*sin(2*PI*3*t)):s=48000:d=20",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    )?;
    let outro = make(
        "outro.mp4",
        &[
            &[
                "-f",
                "lavfi",
                "-i",
                "smptebars=size=1280x720:rate=30:duration=4",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=392:sample_rate=48000:duration=4",
            ][..],
            &hevc[..],
        ]
        .concat(),
    )?;
    let music = make(
        "music.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.25*sin(2*PI*220*t):s=48000:d=30",
        ],
    )?;
    let logo = make(
        "logo.png",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=orange:size=640x360:duration=1",
            "-frames:v",
            "1",
        ],
    )?;
    Ok(vec![intro, main, outro, music, logo])
}

/// The flat timeline index of the clip on track `name` (V1, A2…) that covers
/// `time`, as the timeline and the selection count clips.
pub(super) fn clip_at(
    runtime: &NativeExportRuntime,
    name: &str,
    time: RationalTime,
) -> TestResult<i32> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .ok_or("missing sequence")?;
    let placements = track_layout::placements(&sequence.tracks);
    let mut index: i32 = 0;
    for (track, placed) in sequence.tracks.iter().zip(&placements) {
        for clip in &track.clips {
            let end = clip.timeline_start.checked_add(clip.source_duration)?;
            if placed.name == name && clip.timeline_start <= time && time < end {
                return Ok(index);
            }
            index += 1;
        }
    }
    Err(format!("no clip on {name} at {}s", time.as_seconds_f64()).into())
}

pub(super) fn sequence_seconds(runtime: &NativeExportRuntime) -> f64 {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .map_or(0.0, RationalTime::as_seconds_f64)
}

pub(super) fn select(ui: &PrismStudio, index: i32) {
    ui.set_selected_clip_index(index);
    ui.invoke_clip_selected(index);
}

/// Runs a command and fails with Studio's own message if it reported one.
pub(super) fn run(ui: &PrismStudio, command: &str) -> TestResult {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
    let feedback = ui.get_feedback().to_string();
    let failed = [
        "unavailable",
        "first",
        "cannot",
        "Could not",
        "invalid",
        "Invalid",
        "refused",
        "overlap",
        "No ",
    ]
    .iter()
    .any(|word| feedback.contains(word));
    if failed {
        return Err(format!(
            "{command} on {:?} at {}: {feedback}",
            ui.get_inspector_name(),
            ui.get_clip_start()
        )
        .into());
    }
    Ok(())
}

pub(super) fn key(ui: &PrismStudio, key: &str, command: bool) -> TestResult {
    if ui.invoke_edit_shortcut(key.into(), command, false, false) {
        Ok(())
    } else {
        Err(format!("key {key} did nothing: {}", ui.get_feedback()).into())
    }
}

pub(super) fn probe_seconds(ffprobe: &Path, file: &Path, stream: &str) -> TestResult<f64> {
    let output = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            stream,
            "-show_entries",
            "stream=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?.trim().parse()?)
}

#[allow(clippy::too_many_lines)]
pub(super) fn run_journey(ui: &PrismStudio) -> TestResult {
    let Some((ffmpeg, ffprobe, folder)) = tools("journey")? else {
        return Ok(());
    };
    let files = media(&folder, &ffmpeg)?;
    let project_path = folder.join("Talking head.prism");
    let runtime = fresh_session(ui);

    // 1. Import the intro, main take and outro: they are appended to V1/A1.
    runtime.import_paths(ui, &files[..3], |_| Some(project_path.clone()))?;
    assert!(ui.get_has_project(), "{}", ui.get_feedback());
    assert_eq!(ui.get_media_count(), 3);
    assert!(
        (sequence_seconds(&runtime) - 28.0).abs() < 0.1,
        "{}",
        sequence_seconds(&runtime)
    );
    ui.set_active_workspace("EDIT".into());
    // Each file's picture and sound arrive linked; Ctrl/Cmd-L unlinks the
    // intro, and selecting both halves and pressing it again links them.
    let links = || {
        runtime
            .project
            .borrow()
            .as_ref()
            .map_or(0, |project| project.clip_links().count())
    };
    assert_eq!(links(), 3, "one link per imported file");
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    key(ui, "l", true)?;
    assert!(
        ui.get_feedback().starts_with("Unlinked"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(links(), 2);
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    ui.invoke_clip_extend_selected(clip_at(&runtime, "A1", seconds(1))?);
    key(ui, "l", true)?;
    assert!(
        ui.get_feedback().starts_with("Linked"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(links(), 3);

    // 2. Cut a flub out of the main take: Cmd-K at 10 s and 12 s, then ripple
    //    delete the middle piece.
    for at in [10, 12] {
        runtime.seek_time(ui, seconds(at));
        select(ui, clip_at(&runtime, "V1", seconds(at))?);
        key(ui, "k", true)?;
    }
    select(ui, clip_at(&runtime, "V1", seconds(11))?);
    run(ui, "timeline.ripple_delete")?;
    assert!(
        (sequence_seconds(&runtime) - 26.0).abs() < 0.1,
        "ripple delete closed the gap"
    );

    // 3. Dissolves from the intro into the main take (neither has spare media
    //    at that cut, so the intro's last frame is held) and over the jump cut
    //    left by the flub (spare media both sides).
    select(ui, clip_at(&runtime, "V1", seconds(1))?);
    run(ui, "timeline.toggle_dissolve")?;
    assert!(
        ui.get_feedback().contains("last frame is held"),
        "{}",
        ui.get_feedback()
    );
    select(ui, clip_at(&runtime, "V1", seconds(9))?);
    run(ui, "timeline.toggle_dissolve")?;
    // Paused inside the intro dissolve, Program shows a blended frame.
    runtime.seek_time(ui, RationalTime::new(41, 10)?);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ui.get_has_program_frame() {
        runtime.poll(ui);
        if Instant::now() > deadline || ui.get_preview_status().contains("unavailable") {
            return Err(format!(
                "no Program frame inside the dissolve: {}",
                ui.get_feedback()
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    // Playing through the intro dissolve (4-4.5 s) shows blended frames and
    // carries on into the main take.
    runtime.seek_time(ui, RationalTime::new(7, 2)?);
    run(ui, "playback.play_pause")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let (mut blended, mut was_busy) = (0, false);
    while runtime.playhead.get() < RationalTime::new(11, 2)? {
        runtime.poll(ui);
        let busy = runtime.program_preview.busy.get();
        let playhead = runtime.playhead.get();
        let inside = playhead >= seconds(4) && playhead < RationalTime::new(9, 2)?;
        if inside && was_busy && !busy {
            blended += 1;
        }
        was_busy = busy;
        if !ui.get_playing() || Instant::now() > deadline {
            return Err(format!("playback stopped in the dissolve: {}", ui.get_feedback()).into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    run(ui, "playback.play_pause")?;
    eprintln!("blended frames during a 0.5 s dissolve: {blended}");
    // An optimised build (as testers run Studio) shows the dissolve at the
    // full frame rate (about 15 frames here); an unoptimised test build is too
    // slow to count on.
    if !cfg!(debug_assertions) {
        assert!(
            blended >= 10,
            "only {blended} blended frames in a 0.5 s dissolve"
        );
    }

    // 4. A title over the opening and a chapter marker.
    runtime.seek_time(ui, seconds(0));
    run(ui, "timeline.add_title")?;
    ui.set_title_text("Welcome".into());
    run(ui, "timeline.apply_title")?;
    runtime.seek_time(ui, seconds(8));
    // A clip is still selected, so M would mark that clip; a chapter marker
    // goes on the sequence through Markers › Add Sequence Marker.
    run(ui, "timeline.add_sequence_marker")?;
    assert_eq!(ui.get_timeline_markers().row_count(), 1);

    // 5. Music on its own track from the start, quieter, with fades.
    runtime.import_paths(ui, &files[3..4], |_| None)?;
    let end = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .ok_or("missing duration")?;
    let music = clip_at(&runtime, "A1", end.checked_sub(seconds(1))?)?;
    select(ui, music);
    run(ui, "timeline.clip_track_down")?;
    select(ui, clip_at(&runtime, "A2", end.checked_sub(seconds(1))?)?);
    ui.set_clip_start("0".into());
    run(ui, "timeline.apply_timing")?;
    let music = clip_at(&runtime, "A2", seconds(1))?;
    select(ui, music);
    ui.set_clip_fade_in("1".into());
    ui.set_clip_fade_out("2".into());
    run(ui, "timeline.apply_fades")?;
    let strip = ui
        .get_mixer_tracks()
        .iter()
        .position(|strip| strip.name == "A2")
        .ok_or("no A2 strip in the Mixer")?;
    ui.invoke_mixer_action(i32::try_from(strip)?, "gain".into(), "-12".into());
    assert!(
        ui.get_mixer_tracks()
            .row_data(strip)
            .is_some_and(|strip| strip.gain_db == "-12.0 dB")
    );

    // 6. A logo on V2 for the first 10 s, scaled down into a corner, fading in.
    // Import appends at the end of the sequence.
    let end = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .ok_or("missing duration")?;
    runtime.import_paths(ui, &files[4..5], |_| None)?;
    let inside_logo = end.checked_add(RationalTime::new(1, 2)?)?;
    select(ui, clip_at(&runtime, "V1", inside_logo)?);
    run(ui, "timeline.clip_track_up")?;
    select(ui, clip_at(&runtime, "V2", inside_logo)?);
    ui.set_clip_start("0".into());
    ui.set_clip_duration("10".into());
    run(ui, "timeline.apply_timing")?;
    select(ui, clip_at(&runtime, "V2", seconds(1))?);
    ui.set_clip_transform_scale_x("0.3".into());
    ui.set_clip_transform_scale_y("0.3".into());
    ui.set_clip_transform_position_x("700".into());
    ui.set_clip_transform_position_y("-350".into());
    run(ui, "timeline.apply_transform")?;
    ui.set_keyframe_property("opacity".into());
    for (time, value) in [("0", "0"), ("1", "1")] {
        ui.set_keyframe_time(time.into());
        ui.set_keyframe_value(value.into());
        run(ui, "timeline.set_keyframe")?;
    }

    // 7. Play a little (simulated device in tests) and stop.
    runtime.seek_time(ui, seconds(0));
    run(ui, "playback.play_pause")?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while runtime.playhead.get() <= RationalTime::new(1, 2)? {
        runtime.poll(ui);
        if Instant::now() > deadline {
            return Err(format!("playback never advanced: {}", ui.get_feedback()).into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    run(ui, "playback.play_pause")?;

    // 8. Undo and redo several steps, save, close and reopen.
    let before = sequence_seconds(&runtime);
    let clips = ui.get_timeline_clips().row_count();
    for _ in 0..4 {
        run(ui, "edit.undo")?;
    }
    for _ in 0..4 {
        run(ui, "edit.redo")?;
    }
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        clips,
        "redo restored every clip"
    );
    run(ui, "project.save")?;
    runtime.open_project_at(ui, &project_path)?;
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        clips,
        "the timeline reopened intact"
    );
    assert!((sequence_seconds(&runtime) - before).abs() < 1e-6);

    // 9. Export 1080p H.264 and check the file against the timeline.
    // Export Frame: the frame at 1 s as a canvas-size PNG.
    runtime.seek_time(ui, seconds(1));
    let still = folder.join("Thumbnail.png");
    runtime.export_frame_to(ui, &still)?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while !ui.get_feedback().contains("Exported frame") {
        runtime.poll(ui);
        if ui.get_feedback().contains("Could not") || Instant::now() > deadline {
            return Err(format!("frame export: {}", ui.get_feedback()).into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let probe = Process::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(&still)
        .output()?;
    assert_eq!(String::from_utf8(probe.stdout)?.trim(), "png,1920,1080");

    let output = folder.join("Talking head.mp4");
    export(ui, &runtime, &output)?;
    let video = probe_seconds(&ffprobe, &output, "v:0")?;
    let audio = probe_seconds(&ffprobe, &output, "a:0")?;
    assert!(
        (video - before).abs() < 0.1,
        "video {video}s vs timeline {before}s"
    );
    assert!(
        (audio - before).abs() < 0.1,
        "audio {audio}s vs timeline {before}s"
    );

    runtime.autosave_scheduler.borrow_mut().take();
    drop(runtime);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

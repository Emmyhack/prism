//! The vertical short and screen-recorded tutorial projects from
//! `docs/development/DOGFOOD.md`, done through Studio's UI with stand-in
//! media. Like the other journeys they run inside the offscreen workspace
//! test when `PRISM_JOURNEYS=all`.

use super::PrismStudio;
use super::journey_tests::{
    TestResult, clip_at, export_with_preset, fresh_session, key, make, probe_seconds, run, seconds,
    select, sequence_seconds, tools,
};
use super::toolkit::Model;
use std::path::Path;
use std::process::Command as Process;

/// Width and height of the first video stream.
fn probe_size(ffprobe: &Path, file: &Path) -> TestResult<(u32, u32)> {
    let output = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
        ])
        .arg(file)
        .output()?;
    let text = String::from_utf8(output.stdout)?;
    let (width, height) = text.trim().split_once('x').ok_or("no video size")?;
    Ok((width.parse()?, height.parse()?))
}

/// The `WebVTT` sidecar the vertical short exports beside its video.
const SHORT_VTT: &str = "WEBVTT\n\n1\n00:00:04.000 --> 00:00:05.500\nWatch this\n\n2\n00:00:06.000 --> 00:00:07.500\nTold you\n\n";

/// A 9:16 short cut from landscape footage: switch the sequence to vertical,
/// keep the strongest moments, reframe by hand, add a bold title, export
/// with the vertical preset.
pub(super) fn vertical_short(ui: &PrismStudio) -> TestResult {
    let Some((ffmpeg, ffprobe, folder)) = tools("short")? else {
        return Ok(());
    };
    let source = make(
        &folder,
        &ffmpeg,
        "landscape.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "mandelbrot=size=1280x720:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=48000:duration=20",
            "-t",
            "20",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    )?;
    let project_path = folder.join("Short.prism");
    let runtime = fresh_session(ui);
    runtime.import_paths(ui, &[source], |_| Some(project_path.clone()))?;
    ui.set_active_workspace("EDIT".into());

    // 1. Make the sequence vertical (Sequence › Frame Size).
    run(ui, "sequence.frame_vertical")?;
    // 2. Keep 2-6 s and 12-16 s: cut at 2, 6, 12 and 16 on all tracks and
    //    ripple delete the rest, last piece first.
    for at in [2, 6, 12, 16] {
        runtime.seek_time(ui, seconds(at));
        if !ui.invoke_edit_shortcut("k".into(), true, true, false) {
            return Err(
                format!("Add Edit to All Tracks did nothing: {}", ui.get_feedback()).into(),
            );
        }
    }
    for at in [18, 9, 1] {
        select(ui, clip_at(&runtime, "V1", seconds(at))?);
        ui.invoke_clip_extend_selected(clip_at(&runtime, "A1", seconds(at))?);
        run(ui, "timeline.ripple_delete")?;
    }
    assert!(
        (sequence_seconds(&runtime) - 8.0).abs() < 0.1,
        "{}",
        sequence_seconds(&runtime)
    );
    // 3. Reframe: fill the frame's height and centre the subject.
    for at in [1, 5] {
        select(ui, clip_at(&runtime, "V1", seconds(at))?);
        ui.set_clip_transform_scale_x("3.2".into());
        ui.set_clip_transform_scale_y("3.2".into());
        ui.set_clip_transform_position_x("0".into());
        run(ui, "timeline.apply_transform")?;
    }
    // 4. A bold title.
    runtime.seek_time(ui, seconds(0));
    run(ui, "timeline.add_title")?;
    ui.set_title_text("WAIT FOR IT".into());
    ui.set_title_font_weight("Bold".into());
    ui.set_title_font_size("120".into());
    run(ui, "timeline.apply_title")?;
    // 5. Captions from an SRT file, burned in and written beside the video.
    let srt = "1\n00:00:04,000 --> 00:00:05,500\nWatch this\n\n2\n00:00:06,000 --> 00:00:07,500\nTold you\n\n";
    let srt_path = folder.join("Short captions.srt");
    std::fs::write(&srt_path, srt)?;
    let sequence_id = *runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.keys().next())
        .ok_or("no sequence")?;
    runtime.import_captions_from(ui, sequence_id, &srt_path)?;
    assert_eq!(ui.get_captions().row_count(), 2, "{}", ui.get_feedback());
    ui.set_export_burn_captions(true);
    ui.set_export_caption_sidecar(true);
    ui.set_export_caption_webvtt(true);
    // With a loudness report beside it.
    ui.invoke_command_invoked("export.loudness_1".into());
    ui.set_export_loudness_report(true);
    // 6. Export 1080 × 1920.
    let output = folder.join("Short.mp4");
    export_with_preset(ui, &runtime, &output, 2)?;
    assert_eq!(probe_size(&ffprobe, &output)?, (1080, 1920));
    assert_eq!(
        std::fs::read_to_string(output.with_extension("vtt"))?,
        SHORT_VTT
    );
    let report = std::fs::read_to_string(folder.join("Short.loudness.txt"))?;
    assert!(report.contains("File: Short.mp4\n"), "{report}");
    assert!(
        report.contains("Target: -14.0 LUFS integrated, true-peak ceiling -1.0 dBTP\n"),
        "{report}"
    );
    ui.invoke_command_invoked("export.loudness_0".into());
    ui.set_export_loudness_report(false);
    let video = probe_seconds(&ffprobe, &output, "v:0")?;
    assert!((video - 8.0).abs() < 0.1, "video {video}s");
    runtime.autosave_scheduler.borrow_mut().take();
    drop(runtime);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// A screen recording with a separate voice-over: zoom into detail with
/// scale keyframes, cut waiting time, mark the steps, put a logo over the
/// whole video, export.
#[allow(clippy::too_many_lines)]
pub(super) fn tutorial(ui: &PrismStudio) -> TestResult {
    let Some((ffmpeg, ffprobe, folder)) = tools("tutorial")? else {
        return Ok(());
    };
    let screen = make(
        &folder,
        &ffmpeg,
        "screen.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=1920x1080:rate=30:duration=30",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ],
    )?;
    let voice = make(
        &folder,
        &ffmpeg,
        "voiceover.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.3*sin(2*PI*150*t)*(0.5+0.5*sin(2*PI*3*t)):s=48000:d=30",
        ],
    )?;
    let logo = make(
        &folder,
        &ffmpeg,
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
    let project_path = folder.join("Tutorial.prism");
    let runtime = fresh_session(ui);

    // 1. The screen recording, then the voice-over lined up under it.
    runtime.import_paths(ui, &[screen], |_| Some(project_path.clone()))?;
    ui.set_active_workspace("EDIT".into());
    runtime.import_paths(ui, &[voice], |_| None)?;
    select(ui, clip_at(&runtime, "A1", seconds(40))?);
    ui.set_clip_start("0".into());
    run(ui, "timeline.apply_timing")?;
    assert!(
        (sequence_seconds(&runtime) - 30.0).abs() < 0.1,
        "{}",
        sequence_seconds(&runtime)
    );

    // 2. Cut 10-15 s of waiting from both.
    for at in [10, 15] {
        runtime.seek_time(ui, seconds(at));
        if !ui.invoke_edit_shortcut("k".into(), true, true, false) {
            return Err(
                format!("Add Edit to All Tracks did nothing: {}", ui.get_feedback()).into(),
            );
        }
    }
    select(ui, clip_at(&runtime, "V1", seconds(12))?);
    ui.invoke_clip_extend_selected(clip_at(&runtime, "A1", seconds(12))?);
    run(ui, "timeline.ripple_delete")?;
    assert!((sequence_seconds(&runtime) - 25.0).abs() < 0.1);

    // 3. Markers at each step.
    for step in [0, 8, 16] {
        runtime.seek_time(ui, seconds(step));
        key(ui, "m", false)?;
    }

    // 4. Zoom into a detail from 2 s to 4 s with scale keyframes.
    select(ui, clip_at(&runtime, "V1", seconds(3))?);
    for property in ["scaleX", "scaleY"] {
        ui.set_keyframe_property(property.into());
        for (time, value) in [("2", "1"), ("4", "2")] {
            ui.set_keyframe_time(time.into());
            ui.set_keyframe_value(value.into());
            run(ui, "timeline.set_keyframe")?;
        }
    }

    // 5. A logo on V2 for the whole video, small in a corner.
    let end = sequence_seconds(&runtime);
    runtime.import_paths(ui, &[logo], |_| None)?;
    #[allow(clippy::cast_possible_truncation)]
    let inside_logo = seconds(end.round() as i64);
    select(ui, clip_at(&runtime, "V1", inside_logo)?);
    run(ui, "timeline.clip_track_up")?;
    select(ui, clip_at(&runtime, "V2", inside_logo)?);
    ui.set_clip_start("0".into());
    ui.set_clip_duration(format!("{end}").into());
    run(ui, "timeline.apply_timing")?;
    select(ui, clip_at(&runtime, "V2", seconds(1))?);
    ui.set_clip_transform_scale_x("0.2".into());
    ui.set_clip_transform_scale_y("0.2".into());
    ui.set_clip_transform_position_x("800".into());
    ui.set_clip_transform_position_y("-440".into());
    run(ui, "timeline.apply_transform")?;

    // 6. Export and check against the timeline.
    let output = folder.join("Tutorial.mp4");
    export_with_preset(ui, &runtime, &output, 0)?;
    let video = probe_seconds(&ffprobe, &output, "v:0")?;
    let audio = probe_seconds(&ffprobe, &output, "a:0")?;
    assert!((video - end).abs() < 0.1, "video {video}s vs {end}s");
    assert!((audio - end).abs() < 0.1, "audio {audio}s vs {end}s");
    runtime.autosave_scheduler.borrow_mut().take();
    drop(runtime);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

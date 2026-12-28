//! Interpret Footage's frame rate in Studio (#668): set in the dialog on a
//! real 60 fps source, the Program monitor and playback sound read it at
//! the rate assumed.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::playback_resolution::PlaybackResolution;
use crate::native_ui::preview::program_preview_target;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_project::{MediaFrameRate, Project};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn rate(runtime: &NativeExportRuntime) -> Option<MediaFrameRate> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media_frame_rate(*project.media.keys().next()?))
}

/// Two seconds of 60 fps picture with sound at `media`.
fn make_fast(media: &Path) -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let status = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=60:d=2")
        .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"])
        .args(["-c:v", "libx264", "-g", "1", "-c:a", "aac", "-shortest"])
        .arg(media)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the source".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn an_assumed_frame_rate_plays_in_the_program_monitor_and_its_sound() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-interpret-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("fast.mp4");
    make_fast(&media)?;
    let mut project = Project::new("Interpret rate");
    insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), true)?;
    let path = folder.join("rate.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    runtime.refresh_cards(&ui, true);
    window.draw("EDIT")?;
    let card = window
        .probe()
        .media_rows
        .first()
        .map(egui::Rect::center)
        .ok_or("the source is not listed")?;
    window.right_click(card)?;
    window.click(
        window
            .named("Interpret Footage…")
            .ok_or("no Interpret Footage…")?,
    )?;
    assert!(
        window.named("Use Frame Rate from File (60)").is_some(),
        "the file's own rate is named"
    );
    let assume = window
        .named("Assume this frame rate:")
        .ok_or("no Assume this frame rate:")?;
    window.click(assume + egui::vec2(131.0, 0.0))?;
    window.frame(vec![egui::Event::Text("24".into())])?;
    assert!(ui.get_interpret_assume_rate(), "typing a rate chooses it");
    window.draw("INTERPRET_RATE")?;
    window.click(window.named("OK").ok_or("no OK")?)?;
    assert_eq!(ui.get_feedback().as_str(), "Frame rate: 24 fps");
    assert_eq!(
        rate(&runtime),
        MediaFrameRate::new(
            RationalTime::from_integer(24),
            RationalTime::from_integer(60)
        )
    );

    // One second into the clip shows file time 0.4 s, stepping through the
    // file at 0.4× speed, as export does.
    {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let sequence = project.sequences.values().next().ok_or("no sequence")?;
        let target = program_preview_target(
            project,
            sequence,
            RationalTime::from_integer(1),
            PlaybackResolution::Full,
            None,
            |asset| PathBuf::from(&asset.source_path),
        )
        .ok_or("no picture")?;
        assert_eq!(target.source_time, RationalTime::new(2, 5)?);
        assert_eq!(target.speed, RationalTime::new(2, 5)?);
        // The sound plays at the same rate.
        let (plan, notice) = crate::native_ui::mix_playback::playback_plan(
            project,
            &mut crate::native_ui::mix_playback::SourceTable::default(),
            &crate::native_ui::media_tool("ffprobe"),
        )?;
        assert!(notice.is_none(), "{notice:?}");
        let slow = RationalTime::new(2, 5)?;
        assert!(
            plan.sources.iter().any(|source| source.key.speed == slow),
            "the sound is read at 0.4×"
        );
    }

    // Undo returns it to the file's rate.
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(rate(&runtime), None);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// Waits until the Source monitor has loaded the selected media.
fn wait_for_source(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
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

/// Stage 3 (#672): the Source monitor, the length edits are checked
/// against, and a whole-file drop all use the source's length as read.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn an_assumed_frame_rate_sets_the_source_length_everywhere() -> TestResult {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-interpret-length-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("fast.mp4");
    make_fast(&media)?;
    let mut project = Project::new("Interpret length");
    insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), true)?;
    let path = folder.join("length.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    let seconds = RationalTime::from_integer;
    let half = |value: i64| RationalTime::new(value, 2);

    // As filmed: two seconds, marked from one second to the end.
    runtime.select_media(&ui, 0);
    wait_for_source(&ui, &runtime)?;
    assert_eq!(runtime.source_duration.get(), seconds(2));
    runtime.source_in.set(seconds(1));
    runtime.source_out.set(seconds(2));
    runtime.seek_source_time(&ui, seconds(1));

    // Read at 24 fps the source lasts five seconds, and the monitor stays
    // on the same frames: its marks and position move with them.
    ui.invoke_command_invoked("media.interpret.0.-1.24".into());
    assert_eq!(ui.get_feedback().as_str(), "Frame rate: 24 fps");
    assert_eq!(runtime.source_duration.get(), seconds(5));
    assert_eq!(runtime.source_in.get(), half(5)?);
    assert_eq!(runtime.source_out.get(), seconds(5));
    assert_eq!(runtime.source_position.get(), half(5)?);
    assert_eq!(runtime.selected_file_time(&ui, half(5)?), seconds(1));
    // A decode now reports the file's length; the monitor keeps five.
    ui.set_has_source_frame(false);
    runtime.seek_source_time(&ui, seconds(3));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ui.get_has_source_frame() {
        runtime.poll(&ui);
        if Instant::now() > deadline {
            return Err("the Source monitor never showed the frame".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(runtime.source_duration.get(), seconds(5));

    // Edits are checked against five seconds, not two.
    let (before, media_id) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        (
            project.clone(),
            *project.media.keys().next().ok_or("no media")?,
        )
    };
    assert_eq!(runtime.media_length(&before, media_id), Some(seconds(5)));
    let longer = |length: i64| {
        let mut after = before.clone();
        for clip in after
            .sequences
            .values_mut()
            .flat_map(|sequence| &mut sequence.tracks)
            .flat_map(|track| &mut track.clips)
        {
            clip.source_duration = seconds(length);
        }
        after
    };
    assert!(runtime.check_source_bounds(&before, &longer(4)).is_ok());
    assert!(runtime.check_source_bounds(&before, &longer(6)).is_err());

    // Undo: two seconds again, the marks back on the same frames.
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(runtime.source_duration.get(), seconds(2));
    assert_eq!(runtime.source_in.get(), seconds(1));
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

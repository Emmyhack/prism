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
use std::path::PathBuf;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn rate(runtime: &NativeExportRuntime) -> Option<MediaFrameRate> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media_frame_rate(*project.media.keys().next()?))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn an_assumed_frame_rate_plays_in_the_program_monitor_and_its_sound() -> TestResult {
    set_active(None);
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-interpret-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("fast.mp4");
    let status = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=60:d=2")
        .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"])
        .args(["-c:v", "libx264", "-g", "1", "-c:a", "aac", "-shortest"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the source".into());
    }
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

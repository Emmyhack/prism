//! Detect Scene Cuts in the running workspace (#568), on a source with
//! hard cuts at 1.5 s and 3 s and a linked sound: splitting is one
//! undoable step that splits the sound too; markers are named by scene;
//! running the command again cancels a search; clips it cannot search are
//! refused. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    project_edit::insert_media_into_project,
};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn source(folder: &Path) -> TestResult<PathBuf> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let path = folder.join("shots.mp4");
    let status = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x180:rate=30:duration=1.5")
        .args(["-f", "lavfi", "-i"])
        .arg("mandelbrot=size=320x180:rate=30,trim=duration=1.5,setpts=PTS-STARTPTS")
        .args(["-f", "lavfi", "-i"])
        .arg("smptebars=size=320x180:rate=30:duration=1")
        .args(["-f", "lavfi", "-i"])
        .arg("sine=frequency=440:sample_rate=48000:duration=4")
        .args([
            "-filter_complex",
            "[0:v]format=yuv420p[a];[1:v]format=yuv420p[b];[2:v]format=yuv420p[c];\
             [a][b][c]concat=n=3:v=1[v]",
            "-map",
            "[v]",
            "-map",
            "3:a",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("the source was not made".into());
    }
    Ok(path)
}

/// Each track's clip starts, in seconds.
fn starts(runtime: &NativeExportRuntime) -> Vec<(TrackKind, Vec<f64>)> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .map(|sequence| {
            sequence
                .tracks
                .iter()
                .map(|track| {
                    (
                        track.kind,
                        track
                            .clips
                            .iter()
                            .map(|clip| clip.timeline_start.as_seconds_f64())
                            .collect(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn markers(runtime: &NativeExportRuntime) -> Vec<(f64, String)> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .map(|sequence| {
            sequence
                .markers
                .iter()
                .map(|marker| (marker.time.as_seconds_f64(), marker.label.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Runs Detect Scene Cuts on clip 0 and waits for it.
fn detect(ui: &PrismStudio, runtime: &NativeExportRuntime, split: bool) {
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.scene_cuts".into());
    assert!(ui.get_scene_dialog_open(), "{}", ui.get_feedback());
    ui.set_scene_dialog_split(split);
    ui.set_scene_dialog_sensitivity("medium".into());
    ui.invoke_command_invoked("clip.scene_cuts_apply".into());
    assert!(!ui.get_scene_dialog_open());
    assert!(runtime.scene_cuts_running(), "{}", ui.get_feedback());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while runtime.scene_cuts_running() && std::time::Instant::now() < deadline {
        runtime.poll(ui);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!runtime.scene_cuts_running(), "the search ended");
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn scene_cuts_split_or_mark_the_clip_as_one_edit() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-scene-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = source(&folder)?;
    let mut project = Project::new("Shots");
    insert_media_into_project(&mut project, &media, RationalTime::from_integer(4), true)?;
    let path = folder.join("shots.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    let whole = vec![(TrackKind::Video, vec![0.0]), (TrackKind::Audio, vec![0.0])];
    assert_eq!(starts(&runtime), whole);

    // Split: picture and sound both, in one step.
    let depth = runtime.undo.borrow().len();
    detect(&ui, &runtime, true);
    let cut = vec![
        (TrackKind::Video, vec![0.0, 1.5, 3.0]),
        (TrackKind::Audio, vec![0.0, 1.5, 3.0]),
    ];
    assert_eq!(starts(&runtime), cut, "{}", ui.get_feedback());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    assert!(
        ui.get_feedback().contains("at 2 scene cuts"),
        "{}",
        ui.get_feedback()
    );
    runtime.apply_history(&ui, false)?;
    assert_eq!(starts(&runtime), whole, "one undo joins them again");

    // Markers, named by the scene they start.
    detect(&ui, &runtime, false);
    assert_eq!(starts(&runtime), whole);
    assert_eq!(
        markers(&runtime),
        vec![(1.5, "Scene 2".to_owned()), (3.0, "Scene 3".to_owned())],
        "{}",
        ui.get_feedback()
    );
    runtime.apply_history(&ui, false)?;
    assert!(markers(&runtime).is_empty());

    // Running the command again cancels the search.
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.scene_cuts".into());
    ui.invoke_command_invoked("clip.scene_cuts_apply".into());
    assert!(runtime.scene_cuts_running(), "{}", ui.get_feedback());
    ui.invoke_command_invoked("clip.scene_cuts".into());
    assert!(!runtime.scene_cuts_running());
    assert!(!ui.get_scene_dialog_open(), "cancelling opens no dialog");
    assert_eq!(ui.get_feedback(), "Scene detection cancelled");
    assert_eq!(starts(&runtime), whole);

    // A sound clip is refused.
    ui.set_selected_clip_index(1);
    ui.invoke_command_invoked("clip.scene_cuts".into());
    assert!(!ui.get_scene_dialog_open());
    assert!(
        ui.get_feedback().contains("needs a video clip"),
        "{}",
        ui.get_feedback()
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

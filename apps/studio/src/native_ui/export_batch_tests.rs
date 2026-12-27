//! The export queue (#606): jobs keep the project as it was when added,
//! run one after another, and a job that cannot run does not stop the rest.

use super::export_batch::BatchState;
use crate::native_ui::active_sequence::set_active;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks, media_tool,
};
use prism_export::ExportFormat;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::rc::Rc;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A runtime and UI with a project holding `media` (`seconds` long) on the
/// open sequence, saved in `folder`.
fn session(
    folder: &Path,
    media: &Path,
    seconds: i64,
) -> TestResult<(PrismStudio, Rc<NativeExportRuntime>)> {
    set_active(None);
    let mut project = Project::new("Queue");
    insert_media_into_project(
        &mut project,
        media,
        RationalTime::from_integer(seconds),
        true,
    )?;
    let path = folder.join("queue.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EXPORT".into());
    Ok((ui, runtime))
}

/// Queues `output` in `format`; the feedback when it is refused.
fn add(ui: &PrismStudio, output: &Path, format: ExportFormat) -> Result<(), String> {
    let index = ExportFormat::ALL
        .iter()
        .position(|candidate| *candidate == format)
        .and_then(|index| i32::try_from(index).ok())
        .ok_or("unknown format")?;
    ui.set_export_format_index(index);
    ui.set_export_output(output.display().to_string().into());
    let before = ui.export_batch().len();
    ui.set_feedback("".into());
    ui.invoke_command_invoked("export.batch_add".into());
    if ui.export_batch().len() == before + 1 {
        Ok(())
    } else {
        Err(ui.get_feedback().to_string())
    }
}

fn states(runtime: &NativeExportRuntime) -> Vec<BatchState> {
    runtime
        .export_batch
        .borrow()
        .jobs
        .iter()
        .map(|job| job.state.clone())
        .collect()
}

#[test]
fn the_queue_refuses_a_destination_twice_and_removes_jobs() -> TestResult {
    let folder = std::env::temp_dir().join(format!("prism-queue-unit-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("take.mp4");
    let (ui, runtime) = session(&folder, &media, 2)?;
    ui.set_can_export(true);
    if super::media_runtime_status().is_err() {
        return Ok(());
    }
    add(&ui, &folder.join("a.mp4"), ExportFormat::default())?;
    let refused = add(&ui, &folder.join("a.mp4"), ExportFormat::default())
        .err()
        .ok_or("the same destination is refused")?;
    assert!(refused.contains("already queued"), "{refused}");
    // Export itself refuses a queued destination too.
    ui.invoke_command_invoked("export.queue".into());
    assert!(
        ui.get_feedback().contains("is queued"),
        "{}",
        ui.get_feedback()
    );
    add(&ui, &folder.join("a.wav"), ExportFormat::Wav)?;
    assert_eq!(states(&runtime), [BatchState::Waiting, BatchState::Waiting]);
    let rows = ui.export_batch();
    assert_eq!(rows[1].name.as_str(), "a.wav");
    assert!(rows[1].detail.contains("WAV audio"), "{}", rows[1].detail);
    assert_eq!(rows[1].status.as_str(), "Waiting");
    ui.invoke_command_invoked("export.batch_remove.0".into());
    assert_eq!(ui.export_batch().len(), 1);
    assert_eq!(ui.export_batch()[0].name.as_str(), "a.wav");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// Seconds of the first stream of `kind` in `path`.
fn stream_seconds(ffprobe: &Path, path: &Path, kind: &str) -> TestResult<f64> {
    let output = Process::new(ffprobe)
        .args(["-v", "error", "-select_streams", kind])
        .args(["-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()?;
    let text = String::from_utf8(output.stdout)?;
    Ok(text.trim().parse()?)
}

fn has_stream(ffprobe: &Path, path: &Path, kind: &str) -> TestResult<bool> {
    let output = Process::new(ffprobe)
        .args(["-v", "error", "-select_streams", kind])
        .args(["-show_entries", "stream=index", "-of", "csv=p=0"])
        .arg(path)
        .output()?;
    Ok(!String::from_utf8(output.stdout)?.trim().is_empty())
}

#[test]
#[ignore = "requires FFmpeg and ffprobe"]
fn queued_jobs_export_one_after_another_from_their_own_snapshot() -> TestResult {
    let ffmpeg = media_tool("ffmpeg");
    let ffprobe = media_tool("ffprobe");
    let folder = std::env::temp_dir().join(format!("prism-queue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("take.mp4");
    let status = Process::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25:duration=2",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
        .args(["-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac", "-shortest"])
        .arg(&media)
        .status()?;
    assert!(status.success(), "could not make the test media");
    let (ui, runtime) = session(&folder, &media, 2)?;

    let outputs: Vec<PathBuf> = ["web.mp4", "mix.wav", "taken.mp4"]
        .iter()
        .map(|name| folder.join(name))
        .collect();
    add(&ui, &outputs[0], ExportFormat::default())?;
    add(&ui, &outputs[1], ExportFormat::Wav)?;
    add(&ui, &outputs[2], ExportFormat::default())?;
    // Emptying the sequence after queueing changes nothing the jobs export.
    if let Some(project) = runtime.project.borrow_mut().as_mut() {
        for sequence in project.sequences.values_mut() {
            for track in &mut sequence.tracks {
                track.clips.clear();
            }
        }
    }
    // A file appears at the third destination before the queue reaches it.
    std::fs::write(&outputs[2], b"someone else's file")?;

    ui.invoke_command_invoked("export.batch_start".into());
    assert!(
        runtime.export_batch.borrow().running,
        "{}",
        ui.get_feedback()
    );
    let deadline = Instant::now() + Duration::from_secs(300);
    while runtime.export_batch.borrow().running {
        runtime.poll(&ui);
        assert!(Instant::now() < deadline, "the queue did not finish");
        std::thread::sleep(Duration::from_millis(50));
    }
    let finished = states(&runtime);
    assert_eq!(
        finished[..2],
        [BatchState::Done, BatchState::Done],
        "{finished:?}"
    );
    assert!(
        matches!(&finished[2], BatchState::Failed(why) if why.contains("exists")),
        "{finished:?}"
    );
    assert_eq!(
        ui.get_feedback().as_str(),
        "Queue finished: 2 files exported, 1 failed"
    );
    assert_eq!(std::fs::read(&outputs[2])?, b"someone else's file");
    assert!(has_stream(&ffprobe, &outputs[0], "v")?);
    assert!(has_stream(&ffprobe, &outputs[0], "a")?);
    assert!(!has_stream(&ffprobe, &outputs[1], "v")?);
    assert!(has_stream(&ffprobe, &outputs[1], "a")?);
    for output in &outputs[..2] {
        let seconds = stream_seconds(&ffprobe, output, "a")?;
        assert!(
            (seconds - 2.0).abs() < 0.1,
            "{} lasts {seconds}",
            output.display()
        );
    }
    // Finished jobs can be removed; the queue is then empty.
    for _ in 0..3 {
        ui.invoke_command_invoked("export.batch_remove.0".into());
    }
    assert!(ui.export_batch().is_empty());
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

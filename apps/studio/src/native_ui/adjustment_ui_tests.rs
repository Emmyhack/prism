//! Adjustment layers in the running workspace: New Adjustment Layer places
//! one above the clip at the playhead, selected, named in the Project panel
//! and on the timeline, in one undo step; effects apply to it like any clip.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn new_adjustment_layer_goes_above_the_clip_at_the_playhead() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Adjust");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    let path = std::env::temp_dir().join(format!("prism-adjust-ui-{}.prism", std::process::id()));
    let _ = std::fs::remove_file(&path);
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    let video_tracks = |runtime: &NativeExportRuntime| {
        runtime.project.borrow().as_ref().map_or(0, |project| {
            project
                .sequences
                .values()
                .flat_map(|sequence| &sequence.tracks)
                .filter(|track| track.kind == TrackKind::Video)
                .count()
        })
    };
    let (before_tracks, before_clips, depth) = (
        video_tracks(&runtime),
        ui.get_clip_count(),
        runtime.undo.borrow().len(),
    );
    ui.invoke_command_invoked("project.new_adjustment_layer".into());
    assert_eq!(
        ui.get_clip_count(),
        before_clips + 1,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo step");
    assert_eq!(
        video_tracks(&runtime),
        before_tracks + 1,
        "on a new top track"
    );
    assert_eq!(ui.get_inspector_name().as_str(), "Adjustment Layer");
    let card = runtime
        .cards
        .borrow()
        .iter()
        .find(|card| card.name.as_str() == "Adjustment Layer")
        .cloned()
        .ok_or("no adjustment layer card")?;
    assert!(!card.offline, "it has no file, and is not offline");
    {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let layer = project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .find(|clip| project.is_adjustment_media(clip.media_id))
            .ok_or("no adjustment clip")?;
        assert_eq!(layer.timeline_start, RationalTime::ZERO);
        assert_eq!(layer.source_duration, RationalTime::from_integer(5));
    }
    // An effect goes on it like on any clip.
    ui.invoke_command_invoked("effect.apply.3".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 2,
        "{}",
        ui.get_feedback()
    );
    runtime.apply_history(&ui, false)?;
    runtime.apply_history(&ui, false)?;
    assert_eq!(ui.get_clip_count(), before_clips);
    assert_eq!(video_tracks(&runtime), before_tracks);
    let _ = std::fs::remove_file(&path);
    Ok(())
}

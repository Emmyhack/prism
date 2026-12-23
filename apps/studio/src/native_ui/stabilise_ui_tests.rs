//! Stabilise in the running workspace: applying the effect starts a
//! background analysis of the source; the finished analysis is kept
//! without a history step, cached by fingerprint, and survives undo and
//! redo; the clip then moves on every frame.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, VideoEffectKind};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn stabilise_analyses_in_the_background_outside_history() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Steady");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    let path =
        std::env::temp_dir().join(format!("prism-stabilise-ui-{}.prism", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let cache = path.with_extension("prism-cache");
    let _ = std::fs::remove_dir_all(&cache);
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());

    let index = prism_project::VIDEO_EFFECTS
        .iter()
        .position(|kind| matches!(kind, VideoEffectKind::Stabilise { .. }))
        .ok_or("Stabilise is in the catalogue")?;
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    let depth = runtime.undo.borrow().len();
    ui.invoke_command_invoked(format!("effect.apply.{index}").into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    runtime.poll(&ui);
    assert!(runtime.stabilise_analysing(), "{}", ui.get_feedback());
    assert!(
        ui.get_feedback().contains("for Stabilise"),
        "{}",
        ui.get_feedback()
    );

    let analysed = |runtime: &NativeExportRuntime| {
        runtime.project.borrow().as_ref().is_some_and(|project| {
            project
                .media
                .keys()
                .any(|media| project.stabilisation_analysis(*media).is_some())
        })
    };
    if std::env::var_os("PRISM_FFMPEG").is_some() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while runtime.stabilise_analysing() && std::time::Instant::now() < deadline {
            runtime.poll(&ui);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(analysed(&runtime), "{}", ui.get_feedback());
        assert!(
            ui.get_feedback().contains("Stabilise is ready"),
            "{}",
            ui.get_feedback()
        );
        assert_eq!(runtime.undo.borrow().len(), depth + 1, "no history step");
        assert_eq!(
            std::fs::read_dir(cache.join("stabilise"))?.count(),
            1,
            "cached by fingerprint"
        );
        // Saved with the project.
        let reopened = prism_persistence::load(&path)?;
        assert_eq!(reopened.stabilisation_analyses().len(), 1);
        // The clip now moves on every frame.
        {
            let project = runtime.project.borrow();
            let project = project.as_ref().ok_or("no project")?;
            let clip = project
                .sequences
                .values()
                .flat_map(|sequence| &sequence.tracks)
                .flat_map(|track| &track.clips)
                .next()
                .ok_or("no clip")?;
            assert!(crate::native_ui::preview::moves_every_frame(project, clip));
        }
        // Undo takes the effect away and keeps the analysis; redo brings
        // the effect back with nothing to analyse.
        runtime.apply_history(&ui, false)?;
        assert!(analysed(&runtime));
        runtime.apply_history(&ui, true)?;
        assert!(analysed(&runtime));
        runtime.poll(&ui);
        assert!(!runtime.stabilise_analysing());
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(&cache);
    Ok(())
}

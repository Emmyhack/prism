//! Maintain Audio Pitch in Speed/Duration (#572): a video clip's dialog
//! sets it on the linked audio, with the speed, as one undoable step; an
//! audio clip's dialog shows it too; a clip with no audio has none.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (kind, speed, keeps pitch) of every clip.
fn clips(runtime: &NativeExportRuntime) -> Vec<(TrackKind, RationalTime, bool)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| {
            track.clips.iter().map(move |clip| {
                (
                    track.kind,
                    clip.speed,
                    project.clip_maintains_pitch(clip.id),
                )
            })
        })
        .collect()
}

#[test]
fn maintain_pitch_goes_to_the_linked_audio_with_the_speed() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-pitch-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Pitch");
    let media = folder.join("interview.mp4");
    insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), true)?;
    let path = folder.join("pitch.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    let half = RationalTime::new(1, 2)?;
    let one = RationalTime::from_integer(1);

    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.speed_dialog".into());
    assert!(ui.get_speed_dialog_open(), "{}", ui.get_feedback());
    assert!(ui.get_speed_dialog_audio(), "linked audio has the setting");
    assert!(ui.get_speed_dialog_pitch(), "kept by default");
    let depth = runtime.undo.borrow().len();
    ui.set_speed_dialog_by_duration(false);
    ui.set_speed_dialog_speed("50%".into());
    ui.set_speed_dialog_pitch(false);
    ui.invoke_command_invoked("clip.speed_apply".into());
    assert_eq!(
        clips(&runtime),
        vec![
            (TrackKind::Video, half, true),
            (TrackKind::Audio, half, false),
        ],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // The dialog shows the clip's setting, from either clip of the pair.
    for index in [0, 1] {
        ui.set_selected_clip_index(index);
        ui.invoke_command_invoked("clip.speed_dialog".into());
        assert!(ui.get_speed_dialog_audio());
        assert!(!ui.get_speed_dialog_pitch(), "clip {index}");
        ui.set_speed_dialog_open(false);
    }

    runtime.apply_history(&ui, false)?;
    assert_eq!(
        clips(&runtime),
        vec![(TrackKind::Video, one, true), (TrackKind::Audio, one, true)],
        "one undo restores both"
    );

    // Saved with the project.
    runtime.apply_history(&ui, true)?;
    let saved = prism_persistence::load(&folder.join("pitch.prism"))?;
    assert_eq!(saved.clips_with_pitch_following_speed().len(), 1);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

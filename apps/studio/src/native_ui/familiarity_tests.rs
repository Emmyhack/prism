//! Checks for the conventions Studio shares with other editors
//! (`docs/development/UI_FAMILIARITY.md`). They run inside the offscreen
//! workspace test, which owns the Slint test platform.

use super::{NativeExportRuntime, PrismStudio};
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::TrackKind;
use slint::Model;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Tracks are named per kind and stacked like other editors, and the Mixer
/// uses the same names; Move Track Up follows the screen.
fn track_names_and_order(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let (sequence_id, original_video) = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .ok_or("missing sequence")?;
        let video = sequence
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video)
            .map(|track| track.id)
            .ok_or("missing video track")?;
        (sequence.id, video)
    };
    for kind in [TrackKind::Audio, TrackKind::Video] {
        runtime.commit(
            ui,
            Command::CreateTrack {
                sequence_id,
                id: TrackId::new(),
                kind,
            },
            "Create test track",
        )?;
    }
    let rows: Vec<(String, i32)> = ui
        .get_tracks()
        .iter()
        .map(|track| (track.name.to_string(), track.display_row))
        .collect();
    // Sequence order is V, A, V: shown as V2 on top, V1, then A1.
    assert_eq!(
        rows,
        [
            ("V1".to_owned(), 1),
            ("A1".to_owned(), 2),
            ("V2".to_owned(), 0)
        ]
    );
    assert_eq!(ui.get_video_track_count(), 2);
    assert_eq!(
        ui.get_mixer_tracks()
            .row_data(0)
            .map(|strip| strip.name.to_string()),
        Some("A1".to_owned()),
        "the first audio track is A1 in the Mixer too"
    );
    // Select a V1 clip and move its track up: it goes above V2 on screen.
    ui.set_selected_clip_index(0);
    runtime.update_inspector(ui);
    assert_eq!(ui.get_selected_track_index(), 0);
    ui.invoke_command_invoked("timeline.track_up".into());
    let order: Vec<TrackId> = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .map(|sequence| sequence.tracks.iter().map(|track| track.id).collect())
        .unwrap_or_default();
    assert_eq!(
        order.last(),
        Some(&original_video),
        "V1 is now the top track"
    );
    assert_eq!(
        ui.get_tracks()
            .iter()
            .find(|track| track.display_row == 0)
            .map(|track| track.name.to_string()),
        Some("V2".to_owned()),
        "the top track is renumbered V2"
    );
    ui.invoke_command_invoked("timeline.track_up".into());
    assert!(
        ui.get_feedback().contains("already at the top"),
        "{}",
        ui.get_feedback()
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    track_names_and_order(ui, runtime)
}

//! Selecting and closing gaps: `gap_at` on a sequence, and in the offscreen
//! workspace test a real click on a gap, the Delete key, the right-click menu
//! and undo.

use super::gap_at;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::familiarity_tests::{draw, lane, track_named};
use crate::native_ui::toolkit::Model;
use crate::native_ui::{NativeExportRuntime, PrismStudio};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Clip, ClipTransform, NORMAL_SPEED, Sequence, Track, TrackKind};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn clip(start: i64, length: i64) -> Clip {
    Clip {
        speed: NORMAL_SPEED,
        id: ClipId::new(),
        media_id: MediaAssetId::new(),
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(length),
        transform: ClipTransform::default(),
    }
}

#[test]
fn a_gap_runs_from_the_clip_before_to_the_clip_after() {
    let video = Track {
        id: TrackId::new(),
        kind: TrackKind::Video,
        clips: vec![clip(6, 2), clip(1, 2)],
        locked: false,
        visible: true,
        muted: false,
    };
    let audio = Track {
        id: TrackId::new(),
        kind: TrackKind::Audio,
        clips: vec![clip(0, 8)],
        locked: false,
        visible: true,
        muted: false,
    };
    let sequence = Sequence {
        id: SequenceId::new(),
        name: "Gaps".to_owned(),
        markers: Vec::new(),
        transitions: Vec::new(),
        titles: Vec::new(),
        tracks: vec![video.clone(), audio],
    };
    let s = RationalTime::from_integer;
    // V1 is row 0, A1 row 1. Clips are found in time order.
    let found = |seconds| gap_at(&sequence, 0, seconds).map(|gap| (gap.start, gap.end));
    assert_eq!(found(0.5), Some((s(0), s(1))), "before the first clip");
    assert_eq!(found(4.0), Some((s(3), s(6))), "between clips");
    assert_eq!(found(2.0), None, "over a clip");
    assert_eq!(found(9.0), None, "nothing follows");
    assert_eq!(found(-1.0), None);
    assert_eq!(
        gap_at(&sequence, 0, 4.0).map(|gap| gap.track_id),
        Some(video.id)
    );
    assert_eq!(
        gap_at(&sequence, 1, 4.0),
        None,
        "the audio track has no gap"
    );
    assert_eq!(gap_at(&sequence, 2, 4.0), None, "no such row");
}

/// V1's clip starts, in order.
fn v1_starts(runtime: &NativeExportRuntime) -> Vec<RationalTime> {
    use crate::native_ui::active_sequence::ActiveSequence as _;
    let project = runtime.project.borrow();
    let Some(sequence) = project
        .as_ref()
        .and_then(|project| project.active_sequence())
    else {
        return Vec::new();
    };
    let mut starts: Vec<_> = sequence
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Video)
        .take(1)
        .flat_map(|track| track.clips.iter().map(|clip| clip.timeline_start))
        .collect();
    starts.sort();
    starts
}

/// The timeline row of the video clip under `ratio`.
fn video_clip_at(ui: &PrismStudio, ratio: f32) -> TestResult<i32> {
    let index = ui
        .get_timeline_clips()
        .iter()
        .position(|item| {
            !item.audio && item.start_ratio <= ratio && ratio < item.start_ratio + item.width_ratio
        })
        .ok_or("no video clip there")?;
    Ok(i32::try_from(index)?)
}

/// Runs inside the offscreen workspace test on its single V1 clip: cuts it
/// in three and clears the middle, selects the gap with a real click,
/// closes it with Delete, undoes, closes it again from the right-click
/// menu, and undoes back to the start.
pub(in crate::native_ui) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_active_tool("V".into());
    for at in [0.3, 0.6] {
        ui.set_selected_clips(String::new().into());
        ui.set_selected_clip_index(video_clip_at(ui, at)?);
        ui.invoke_seek(at);
        ui.invoke_command_invoked("timeline.split".into());
    }
    let cut = v1_starts(runtime);
    assert_eq!(cut.len(), 3, "{}", ui.get_feedback());
    let middle = video_clip_at(ui, 0.45)?;
    ui.set_selected_clips(String::new().into());
    runtime.select_clip(ui, middle);
    ui.invoke_command_invoked("timeline.delete".into());
    let with_gap = v1_starts(runtime);
    assert_eq!(with_gap, [cut[0], cut[2]], "{}", ui.get_feedback());
    draw(window, "GAP");

    // Shift+Down and Shift+Up step between edits on any track: the first
    // clip's end, then back to the start.
    ui.invoke_seek(0.0);
    window.key(egui::Key::ArrowDown, egui::Modifiers::SHIFT)?;
    let first_end = {
        use crate::native_ui::active_sequence::ActiveSequence as _;
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("no sequence")?;
        sequence
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter_map(|clip| clip.timeline_end().ok())
            .min()
            .ok_or("no clips")?
    };
    assert_eq!(runtime.playhead.get(), first_end, "{}", ui.get_feedback());
    window.key(egui::Key::ArrowUp, egui::Modifiers::SHIFT)?;
    assert_eq!(runtime.playhead.get(), RationalTime::ZERO);

    // A click in the gap selects it.
    let v1 = track_named(ui, "V1")?;
    window.click(lane(window, 0.45, v1)?)?;
    draw(window, "GAP_SELECTED");
    assert!(ui.get_selected_gap_row() >= 0, "{}", ui.get_feedback());
    assert!(
        ui.get_feedback().starts_with("Selected a "),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_selected_clip_index(), -1);
    let outline = window.probe().selected_gap.ok_or("the gap is not drawn")?;
    let point = lane(window, 0.45, v1)?;
    assert!(outline.contains(point), "{outline:?} around {point:?}");

    // Delete closes it: the last clip moves back to where the gap began.
    window.key(egui::Key::Delete, egui::Modifiers::NONE)?;
    draw(window, "GAP_CLOSED");
    let closed = v1_starts(runtime);
    assert_eq!(closed, [cut[0], cut[1]], "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_gap_row(), -1);

    // Undo brings the gap back; right-click there selects it and offers
    // Ripple Delete.
    runtime.apply_history(ui, false)?;
    assert_eq!(v1_starts(runtime), with_gap);
    draw(window, "GAP");
    window.right_click(lane(window, 0.45, v1)?)?;
    draw(window, "GAP_MENU");
    assert!(ui.get_selected_gap_row() >= 0, "{}", ui.get_feedback());
    ui.invoke_command_invoked("timeline.ripple_delete".into());
    assert_eq!(
        v1_starts(runtime),
        [cut[0], cut[1]],
        "{}",
        ui.get_feedback()
    );

    // A click over a clip selects no gap.
    window.click(lane(window, 0.1, v1)?)?;
    assert_eq!(ui.get_selected_gap_row(), -1);
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        2,
        "only V1's two clips remain"
    );

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}

//! Checks for the conventions Studio shares with other editors
//! (`docs/development/UI_FAMILIARITY.md`). They run inside the offscreen
//! workspace test, which owns the egui test window.

use super::egui_ui::test_window::{TestWindow, clip_centre, lane_point};
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use egui::Pos2;
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::TrackKind;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Draws the window, saving a snapshot when `PRISM_UI_SNAPSHOTS` is set.
pub(super) fn draw(window: &TestWindow, snapshot: &str) {
    let drawn = window.draw(snapshot);
    assert!(drawn.is_ok(), "drawing {snapshot}: {drawn:?}");
}

/// The point where `track` (an index in `tracks`) meets sequence `ratio`.
pub(super) fn lane(window: &TestWindow, ratio: f32, track: usize) -> TestResult<Pos2> {
    lane_point(&window.probe(), ratio, track).ok_or_else(|| "the timeline is not drawn".into())
}

/// The centre of timeline clip `index`.
pub(super) fn clip_point(window: &TestWindow, index: usize) -> TestResult<Pos2> {
    clip_centre(&window.probe(), index).ok_or_else(|| format!("clip {index} is not drawn").into())
}

fn timeline_clicks(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    // Split the single V1 clip in half so the lane holds two clips.
    let depth = runtime.undo.borrow().len();
    assert_eq!(ui.get_timeline_clips().row_count(), 1);
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        2,
        "{}",
        ui.get_feedback()
    );
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_inspector_open(true);
    ui.set_active_tool("V".into());
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_selected_clip_index(-1);
    draw(window, "TIMELINE_CLICKS");
    // Clicking each clip's middle also guards against a trim handle
    // covering it.
    let (first, second) = (clip_point(window, 0)?, clip_point(window, 1)?);
    window.click(second)?;
    assert_eq!(ui.get_selected_clip_index(), 1, "left click selects a clip");
    window.click(first)?;
    assert_eq!(ui.get_selected_clip_index(), 0);
    window.right_click(second)?;
    assert_eq!(
        ui.get_selected_clip_index(),
        0,
        "opening the menu does not select"
    );
    // Dismiss the menu by clicking empty timeline, then clicks work again.
    let (lanes, _) = window.probe().lanes.ok_or("the timeline is not drawn")?;
    window.click(egui::pos2(lanes.center().x, lanes.bottom() - 20.0))?;
    draw(window, "TIMELINE_CLICKS");
    window.click(second)?;
    assert_eq!(
        ui.get_selected_clip_index(),
        1,
        "clips take clicks once the menu closes"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clip_index(-1);
    Ok(())
}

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

/// Recent projects (audit item 8): opens and saves are listed newest first,
/// a missing project is shown and refused, and the list can be cleared. Runs
/// after Save As, so `original` and `copy` both exist on disk.
pub(super) fn recent_projects(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    original: &std::path::Path,
    copy: &std::path::Path,
) -> TestResult {
    let store = original.with_extension("recent-projects.json");
    *runtime.recent_store.borrow_mut() = Some(store.clone());
    let missing = original.with_extension("moved.prism");
    runtime.remember_project(ui, original);
    runtime.remember_project(ui, &missing);
    runtime.set_project_path(ui, copy.to_path_buf());
    let listed = |ui: &PrismStudio| -> Vec<(String, bool)> {
        ui.get_recent_projects()
            .iter()
            .map(|item| (item.path.to_string(), item.missing))
            .collect()
    };
    let shown = |path: &std::path::Path, missing: bool| (path.display().to_string(), missing);
    assert_eq!(
        listed(ui),
        [
            shown(copy, false),
            shown(&missing, true),
            shown(original, false)
        ]
    );
    ui.set_active_workspace("HOME".into());
    draw(window, "HOME_RECENT");
    ui.invoke_open_recent(1);
    assert!(
        ui.get_feedback().contains("is missing"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.project_path.borrow().as_deref(), Some(copy));
    ui.set_active_workspace("HOME".into());
    ui.invoke_open_recent(2);
    assert_eq!(runtime.project_path.borrow().as_deref(), Some(original));
    assert_eq!(ui.get_active_workspace(), "EDIT");
    assert_eq!(
        runtime
            .project
            .borrow()
            .as_ref()
            .map(prism_project::Project::revision),
        Some(prism_persistence::load(original)?.revision()),
        "the original file is loaded"
    );
    assert_eq!(
        listed(ui).first(),
        Some(&shown(original, false)),
        "opening moves it to the top"
    );
    ui.invoke_command_invoked("project.clear_recent".into());
    assert_eq!(ui.get_recent_projects().row_count(), 0);
    assert!(!store.exists());
    *runtime.recent_store.borrow_mut() = None;
    Ok(())
}

/// Add Video Track, Add Audio Track and Delete Track from the menus; undo
/// brings a deleted track back with its clips.
fn add_and_delete_tracks(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let names = |ui: &PrismStudio| -> Vec<String> {
        let mut rows: Vec<(i32, String)> = ui
            .get_tracks()
            .iter()
            .map(|track| (track.display_row, track.name.to_string()))
            .collect();
        rows.sort();
        rows.into_iter().map(|(_, name)| name).collect()
    };
    let before = names(ui);
    let clips = ui.get_timeline_clips().row_count();
    ui.invoke_command_invoked("timeline.add_video_track".into());
    ui.invoke_command_invoked("timeline.add_audio_track".into());
    assert!(
        ui.get_feedback().contains("Added track A"),
        "{}",
        ui.get_feedback()
    );
    let after = names(ui);
    assert_eq!(after.len(), before.len() + 2);
    assert_eq!(
        after.first().map(String::as_str),
        Some("V2"),
        "new video goes on top"
    );
    // Right-click V1's header › Delete Track removes it and its clips.
    let v1 = ui
        .get_tracks()
        .iter()
        .position(|track| track.name == "V1")
        .ok_or("missing V1")?;
    ui.invoke_track_action(i32::try_from(v1)?, "delete".into());
    assert!(
        ui.get_feedback().contains("Undo restores it"),
        "{}",
        ui.get_feedback()
    );
    assert!(ui.get_timeline_clips().row_count() < clips);
    assert_eq!(names(ui).len(), before.len() + 1);
    runtime.apply_history(ui, false)?;
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        clips,
        "undo restores the clips"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(names(ui), before);
    Ok(())
}

/// `points` of 835-point-wide lanes (the original layout at 1440 × 900), as a
/// distance across this window's lanes, so a drag covers the same time.
pub(super) fn across(window: &TestWindow, points: f32) -> TestResult<f32> {
    let (_, view) = window.probe().lanes.ok_or("the timeline is not drawn")?;
    Ok(view.width * points / 835.0)
}

/// The index in `tracks` of the track named `name`.
pub(super) fn track_named(ui: &PrismStudio, name: &str) -> TestResult<usize> {
    ui.get_tracks()
        .iter()
        .position(|track| track.name.as_str() == name)
        .ok_or_else(|| format!("no track {name}").into())
}

/// A real left-button drag, then a redraw.
pub(super) fn drag(window: &TestWindow, from: Pos2, to: Pos2) -> TestResult {
    window.drag(from, to)?;
    draw(window, "TIMELINE_CLICKS");
    Ok(())
}

/// Which track (by on-screen name) holds the first clip, and its ID.
fn first_clip_track(runtime: &NativeExportRuntime) -> Option<(String, prism_core::ClipId)> {
    let project = runtime.project.borrow();
    let sequence = project.as_ref()?.sequences.values().next()?;
    let placements = super::track_layout::placements(&sequence.tracks);
    sequence
        .tracks
        .iter()
        .enumerate()
        .find_map(|(index, track)| {
            track
                .clips
                .first()
                .map(|clip| (placements[index].name.clone(), clip.id))
        })
}

/// Dragging a clip up a track with the Selection tool moves it there, keeping
/// the clip; the Clip menu moves it back, and moving past the top video
/// track adds one. Video never lands on audio.
fn move_clip_between_tracks(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_active_tool("V".into());
    ui.set_snap_enabled(false);
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.invoke_command_invoked("timeline.add_video_track".into());
    draw(window, "TIMELINE_CLICKS");
    let (track, clip) = first_clip_track(runtime).ok_or("missing clip")?;
    assert_eq!(track, "V1");
    // Drag the clip from V1 up onto V2, the new top row.
    let from = clip_point(window, 0)?;
    let v2 = lane(window, 0.0, track_named(ui, "V2")?)?;
    drag(window, from, egui::pos2(from.x, v2.y))?;
    assert_eq!(
        first_clip_track(runtime),
        Some(("V2".to_owned(), clip)),
        "{}",
        ui.get_feedback()
    );
    assert!(ui.get_feedback().contains("Moved the clip to V2"));
    ui.invoke_command_invoked("timeline.clip_track_down".into());
    assert_eq!(first_clip_track(runtime), Some(("V1".to_owned(), clip)));
    ui.invoke_command_invoked("timeline.clip_track_down".into());
    assert!(
        ui.get_feedback()
            .contains("Video clips stay on video tracks"),
        "{}",
        ui.get_feedback()
    );
    let tracks = ui.get_tracks().row_count();
    ui.invoke_command_invoked("timeline.clip_track_up".into());
    ui.invoke_command_invoked("timeline.clip_track_up".into());
    assert_eq!(ui.get_tracks().row_count(), tracks + 1, "a V3 was added");
    assert_eq!(first_clip_track(runtime), Some(("V3".to_owned(), clip)));
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_snap_enabled(true);
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}

/// Dragging media from the Project panel onto a track places it there (an
/// overwrite edit at the drop time); dropping outside the timeline does nothing.
fn drag_media_to_timeline(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_browser_tab("Media".into());
    ui.set_search("".into());
    ui.set_media_filter(0);
    ui.invoke_filter_changed();
    ui.invoke_command_invoked("timeline.add_video_track".into());
    draw(window, "TIMELINE_CLICKS");
    let clips = ui.get_timeline_clips().row_count();
    // Dropped on the Program monitor: nothing changes.
    let media = window
        .probe()
        .media_rows
        .first()
        .copied()
        .ok_or("no media row")?
        .center();
    let program = window.probe().program.ok_or("no Program monitor")?.center();
    drag(window, media, program)?;
    assert_eq!(ui.get_timeline_clips().row_count(), clips);
    assert_eq!(ui.get_dragging_media(), -1);
    // Dropped on V2 (the top row) near the start.
    drag(window, media, lane(window, 0.015, track_named(ui, "V2")?)?)?;
    assert!(
        ui.get_feedback().contains("Placed"),
        "{}",
        ui.get_feedback()
    );
    assert!(ui.get_timeline_clips().row_count() > clips);
    let on_v2 = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .ok_or("missing sequence")?;
        let placements = super::track_layout::placements(&sequence.tracks);
        sequence
            .tracks
            .iter()
            .zip(&placements)
            .find(|(_, placed)| placed.name == "V2")
            .map(|(track, _)| track.clips.len())
            .unwrap_or_default()
    };
    assert_eq!(on_v2, 1, "the video landed on V2");
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    Ok(())
}

/// Ripple Edit (B): dragging the cut between two clips shortens the first
/// and pulls everything after it back, so no gap opens.
fn ripple_edit_tool(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_snap_enabled(false);
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    assert!(ui.invoke_edit_shortcut("b".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "B");
    let pieces = |runtime: &NativeExportRuntime| -> Vec<(f64, f64)> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .map(|sequence| {
                sequence.tracks[0]
                    .clips
                    .iter()
                    .map(|clip| {
                        (
                            clip.timeline_start.as_seconds_f64(),
                            clip.source_duration.as_seconds_f64(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(pieces(runtime), [(0.0, 0.5), (0.5, 0.5)]);
    draw(window, "TIMELINE_CLICKS");
    // The cut is halfway; drag the first clip's end (its trim handle, just
    // left of the cut) a sixth of the lanes left.
    let cut = lane(window, 0.5, track_named(ui, "V1")?)?;
    let from = egui::pos2(cut.x - 3.0, cut.y);
    drag(
        window,
        from,
        egui::pos2(from.x - across(window, 140.0)?, from.y),
    )?;
    let after = pieces(runtime);
    assert_eq!(after.len(), 2, "{}", ui.get_feedback());
    let (first, second) = (after[0], after[1]);
    assert!(
        first.1 < 0.45 && first.1 > 0.2,
        "first clip shortened: {after:?}"
    );
    assert!(
        (second.0 - first.1).abs() < 1e-9,
        "the second clip starts where the first now ends: {after:?}"
    );
    assert!(
        (second.1 - 0.5).abs() < 1e-9,
        "the second clip is unchanged"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_active_tool("V".into());
    ui.set_snap_enabled(true);
    ui.set_selected_clip_index(-1);
    Ok(())
}

/// Sequence In/Out with the Timeline focused, then Extract (closes the gap)
/// and Lift (leaves it), from the keyboard.
fn sequence_in_out_lift_extract(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let length = |runtime: &NativeExportRuntime| {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next()?.duration().ok())
            .map_or(0.0, prism_timeline::RationalTime::as_seconds_f64)
    };
    let before = length(runtime);
    let source_marks = (runtime.source_in.get(), runtime.source_out.get());
    ui.set_focused_panel("timeline".into());
    ui.set_track_targets("".into());
    runtime.seek_time(ui, prism_timeline::RationalTime::new(1, 4)?);
    assert!(ui.invoke_edit_shortcut("i".into(), false, false, false));
    runtime.seek_time(ui, prism_timeline::RationalTime::new(1, 2)?);
    assert!(ui.invoke_edit_shortcut("o".into(), false, false, false));
    assert!(
        ui.get_sequence_in_ratio() >= 0.0
            && ui.get_sequence_out_ratio() > ui.get_sequence_in_ratio()
    );
    // The Timecode panel's labels: In at 0.25 s, Out at 0.5 s, a quarter
    // second marked.
    let marks = (runtime.sequence_in.get(), runtime.sequence_out.get());
    runtime.handle("timeline.toggle_work_area", ui)?;
    draw(window, "WORK_AREA_HIDDEN");
    assert!(window.probe().sequence_in_handle.is_none());
    assert_eq!(
        (runtime.sequence_in.get(), runtime.sequence_out.get()),
        marks
    );
    assert!(!super::capture_view(ui).show_work_area);
    runtime.handle("timeline.toggle_work_area", ui)?;
    draw(window, "WORK_AREA");
    let probe = window.probe();
    let (_, view) = probe.lanes.ok_or("missing timeline ruler")?;
    let handle = probe
        .sequence_in_handle
        .ok_or("missing work-area In handle")?
        .center();
    let original = runtime.sequence_in.get();
    let position = runtime.playhead.get();
    let mark = ui.get_sequence_in_ratio();
    drag(window, handle, egui::pos2(view.x(mark / 2.0), handle.y))?;
    assert!(
        runtime.sequence_in.get() < original,
        "drag moves sequence In"
    );
    assert_eq!(runtime.playhead.get(), position);
    runtime.sequence_in.set(original);
    runtime.show_sequence_marks(ui);
    let quarter = runtime.display_timecode(prism_timeline::RationalTime::new(1, 4)?);
    assert_eq!(ui.get_sequence_in_label().as_str(), quarter);
    assert_eq!(
        ui.get_sequence_out_label().as_str(),
        runtime.display_timecode(prism_timeline::RationalTime::new(1, 2)?)
    );
    assert_eq!(ui.get_sequence_range_label().as_str(), quarter);
    assert_eq!(
        (runtime.source_in.get(), runtime.source_out.get()),
        source_marks,
        "I and O marked the sequence, not the source"
    );
    assert!(ui.invoke_edit_shortcut("'".into(), false, false, false));
    assert!(
        (length(runtime) - (before - 0.25)).abs() < 1e-6,
        "extract closed the gap: {}",
        ui.get_feedback()
    );
    assert!(
        ui.get_sequence_in_ratio() < 0.0,
        "marks clear after extract"
    );
    runtime.apply_history(ui, false)?;
    runtime.seek_time(ui, prism_timeline::RationalTime::new(1, 4)?);
    ui.invoke_command_invoked("sequence.mark_in".into());
    runtime.seek_time(ui, prism_timeline::RationalTime::new(1, 2)?);
    ui.invoke_command_invoked("sequence.mark_out".into());
    assert!(ui.invoke_edit_shortcut(";".into(), false, false, false));
    assert!(
        (length(runtime) - before).abs() < 1e-6,
        "lift keeps the length"
    );
    assert!(
        ui.get_feedback().contains("leaving a gap"),
        "{}",
        ui.get_feedback()
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    Ok(())
}

/// J plays backward, K stops, L plays forward and faster.
fn jkl_shuttle(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let start = prism_timeline::RationalTime::new(4, 5)?;
    runtime.seek_time(ui, start);
    assert!(ui.invoke_edit_shortcut("j".into(), false, false, false));
    assert!(ui.get_playing());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while runtime.playhead.get() >= prism_timeline::RationalTime::new(3, 5)? {
        runtime.poll(ui);
        if std::time::Instant::now() > deadline {
            return Err(format!("J never moved the playhead back: {}", ui.get_timecode()).into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(ui.invoke_edit_shortcut("k".into(), false, false, false));
    assert!(!ui.get_playing(), "K stops reverse playback");
    let stopped = runtime.playhead.get();
    runtime.poll(ui);
    assert_eq!(
        runtime.playhead.get(),
        stopped,
        "the playhead stays where K stopped it"
    );
    assert!(ui.invoke_edit_shortcut("l".into(), false, false, false));
    assert!(ui.get_playing());
    faster_shuttle(ui, runtime)?;
    assert!(ui.invoke_edit_shortcut("k".into(), false, false, false));
    assert!(!ui.get_playing());
    Ok(())
}

/// Pressing L again doubles the speed, with sound, up to 8×; J turns
/// round and J again doubles backward.
fn faster_shuttle(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    assert!(ui.invoke_edit_shortcut("k".into(), false, false, false));
    runtime.seek_time(ui, prism_timeline::RationalTime::ZERO);
    for _ in 0..2 {
        assert!(ui.invoke_edit_shortcut("l".into(), false, false, false));
    }
    assert_eq!(ui.get_feedback(), "Playing forward 2×");
    assert_eq!(runtime.shuttle.get().map(|shuttle| shuttle.rate), Some(2));
    assert!(runtime.shuttle_audio.borrow().is_some(), "2× plays sound");
    let from = runtime.playhead.get();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let step = prism_timeline::RationalTime::new(1, 5)?;
    // The sequence is a second long, so the shuttle may reach its end (and
    // stop its sound) between checks: note where the sound was each time.
    let mut heard = None;
    while runtime.playhead.get() < from.checked_add(step)? {
        heard = runtime
            .shuttle_audio
            .borrow()
            .as_ref()
            .and_then(super::mix_playback::MixPlayback::position)
            .or(heard);
        runtime.poll(ui);
        if std::time::Instant::now() > deadline {
            return Err(format!("2× never moved the playhead: {}", ui.get_timecode()).into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The sound's clock moved it: the sound ran on from the start.
    let heard = heard.ok_or("the shuttle's sound never started")?;
    assert!(heard > from, "{heard:?}");
    assert!(ui.invoke_edit_shortcut("k".into(), false, false, false));
    assert!(
        runtime.shuttle_audio.borrow().is_none(),
        "K stops the sound"
    );
    runtime.seek_time(ui, prism_timeline::RationalTime::ZERO);
    for _ in 0..4 {
        assert!(ui.invoke_edit_shortcut("l".into(), false, false, false));
    }
    assert_eq!(ui.get_feedback(), "Playing forward 8×");
    assert!(ui.invoke_edit_shortcut("l".into(), false, false, false));
    assert!(
        ui.get_feedback().contains("fastest"),
        "{}",
        ui.get_feedback()
    );
    runtime.seek_time(ui, prism_timeline::RationalTime::new(4, 5)?);
    assert!(ui.invoke_edit_shortcut("j".into(), false, false, false));
    assert_eq!(ui.get_feedback(), "Playing backward");
    assert!(ui.invoke_edit_shortcut("j".into(), false, false, false));
    assert_eq!(ui.get_feedback(), "Playing backward 2×");
    assert_eq!(runtime.shuttle.get().map(|shuttle| shuttle.rate), Some(-2));
    assert!(ui.get_playing());
    // Backward, the same sound runs down and takes the playhead with it.
    assert!(runtime.shuttle_audio.borrow().is_some(), "J plays sound");
    let from = runtime.playhead.get();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while runtime.playhead.get().checked_add(step)? > from {
        runtime.poll(ui);
        if std::time::Instant::now() > deadline {
            return Err(format!("J never moved the playhead: {}", ui.get_timecode()).into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(())
}

/// Where the scrub session's sound is, once it has played.
fn scrub_heard(runtime: &NativeExportRuntime) -> TestResult<prism_timeline::RationalTime> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let heard = runtime
            .scrub_audio
            .borrow()
            .as_ref()
            .and_then(|scrub| scrub.audio.position());
        if let Some(heard) = heard {
            return Ok(heard);
        }
        if std::time::Instant::now() > deadline {
            return Err("the scrub sound never played".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Waits until the scrub session's sound has stopped moving, and returns
/// where it stopped.
fn scrub_settled(runtime: &NativeExportRuntime) -> TestResult<prism_timeline::RationalTime> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut last = scrub_heard(runtime)?;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let now = scrub_heard(runtime)?;
        if now == last {
            return Ok(now);
        }
        last = now;
        if std::time::Instant::now() > deadline {
            return Err("the scrub sound never stopped".into());
        }
    }
}

/// Audio scrubbing: dragging the ruler while paused plays a burst at the
/// playhead that stops by itself, a leftward drag plays backward, a frame
/// step plays, Shift+S turns it off and on, and playing closes it.
fn audio_scrubbing(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    assert!(!ui.get_playing());
    assert!(runtime.audio_scrubbing.get(), "audio scrubbing starts on");
    assert!(runtime.scrub_audio.borrow().is_none());
    draw(window, "SCRUB");
    let probe = window.probe();
    let ruler = probe.ruler.ok_or("missing timeline ruler")?;
    let (_, view) = probe.lanes.ok_or("missing timeline lanes")?;
    let y = ruler.center().y;
    drag(
        window,
        egui::pos2(view.x(0.1), y),
        egui::pos2(view.x(0.7), y),
    )?;
    assert!(ui.get_playhead_ratio() > 0.6, "{}", ui.get_playhead_ratio());
    assert!(
        runtime.scrub_audio.borrow().is_some(),
        "dragging the ruler plays sound"
    );
    // The burst ends by itself, a little past where the drag stopped.
    let playhead = runtime.playhead.get();
    let stopped = scrub_settled(runtime)?;
    let burst = prism_timeline::RationalTime::new(1, 5)?;
    assert!(stopped > playhead.checked_sub(burst)?, "{stopped:?}");
    assert!(stopped <= playhead.checked_add(burst)?, "{stopped:?}");
    // Dragging left plays backward: the sound ends before the playhead.
    drag(
        window,
        egui::pos2(view.x(0.7), y),
        egui::pos2(view.x(0.3), y),
    )?;
    let playhead = runtime.playhead.get();
    let stopped = scrub_settled(runtime)?;
    assert!(stopped < playhead, "{stopped:?} {playhead:?}");
    // A frame step plays that frame forward.
    runtime.handle("playback.step_forward", ui)?;
    let playhead = runtime.playhead.get();
    let stopped = scrub_settled(runtime)?;
    assert!(stopped >= playhead, "{stopped:?} {playhead:?}");
    // Shift+S turns it off, closing the session; dragging is then silent.
    assert!(ui.invoke_edit_shortcut("s".into(), false, true, false));
    assert!(!runtime.audio_scrubbing.get());
    assert!(runtime.scrub_audio.borrow().is_none());
    drag(
        window,
        egui::pos2(view.x(0.3), y),
        egui::pos2(view.x(0.5), y),
    )?;
    assert!(runtime.scrub_audio.borrow().is_none(), "off is silent");
    assert!(ui.invoke_edit_shortcut("s".into(), false, true, false));
    assert!(runtime.audio_scrubbing.get());
    // Playing closes the scrub session.
    drag(
        window,
        egui::pos2(view.x(0.5), y),
        egui::pos2(view.x(0.2), y),
    )?;
    assert!(runtime.scrub_audio.borrow().is_some());
    runtime.handle("playback.play_pause", ui)?;
    assert!(runtime.scrub_audio.borrow().is_none(), "play closes it");
    runtime.handle("playback.play_pause", ui)?;
    Ok(())
}

/// Track Select Forward (A): pressing a clip selects it and everything after
/// it on every track, and the same drag moves them together.
fn track_select_forward(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_snap_enabled(false);
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    for at in [0.25, 0.5] {
        ui.set_selected_clip_index(i32::try_from(ui.get_timeline_clips().row_count())? - 1);
        ui.invoke_seek(at);
        ui.invoke_command_invoked("timeline.split".into());
    }
    let starts = |runtime: &NativeExportRuntime| -> Vec<f64> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .map(|sequence| {
                sequence.tracks[0]
                    .clips
                    .iter()
                    .map(|clip| clip.timeline_start.as_seconds_f64())
                    .collect()
            })
            .unwrap_or_default()
    };
    let before = starts(runtime);
    assert_eq!(before.len(), 3, "{}", ui.get_feedback());
    assert!(ui.invoke_edit_shortcut("a".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "A");
    draw(window, "TIMELINE_CLICKS");
    // Drag the middle piece (from 0.25 to 0.5 of the sequence) right by
    // about a tenth of the lanes.
    let from = lane(window, 0.375, track_named(ui, "V1")?)?;
    drag(
        window,
        from,
        egui::pos2(from.x + across(window, 84.0)?, from.y),
    )?;
    let after = starts(runtime);
    assert!(
        (after[0] - before[0]).abs() < 1e-9,
        "the first piece stays: {after:?}"
    );
    let moved = after[1] - before[1];
    assert!(
        moved > 0.05 && moved < 0.15,
        "the middle piece moved: {after:?}"
    );
    assert!(
        (after[2] - before[2] - moved).abs() < 1e-9,
        "the last piece moved with it: {after:?}"
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_active_tool("V".into());
    ui.set_snap_enabled(true);
    ui.set_selected_clips("".into());
    ui.set_selected_clip_index(-1);
    Ok(())
}

/// Hand (H): dragging the timeline, even over a clip, pans the view and
/// leaves the project untouched.
fn hand_tool(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_timeline_zoom(2.0);
    ui.set_timeline_offset(0.25);
    let revision = runtime
        .project
        .borrow()
        .as_ref()
        .map(prism_project::Project::revision);
    assert!(ui.invoke_edit_shortcut("h".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "H");
    draw(window, "TIMELINE_CLICKS");
    // Drag a quarter of the lanes left across the clip: the view moves later
    // in the sequence.
    let from = lane(window, 0.661, track_named(ui, "V1")?)?;
    drag(
        window,
        from,
        egui::pos2(from.x - across(window, 200.0)?, from.y),
    )?;
    let offset = ui.get_timeline_offset();
    assert!(offset > 0.3 && offset < 0.45, "panned to {offset}");
    assert_eq!(
        runtime
            .project
            .borrow()
            .as_ref()
            .map(prism_project::Project::revision),
        revision,
        "nothing was edited"
    );
    ui.set_active_tool("V".into());
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    Ok(())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    timeline_clicks(ui, runtime, window)?;
    add_and_delete_tracks(ui, runtime)?;
    move_clip_between_tracks(ui, runtime, window)?;
    drag_media_to_timeline(ui, runtime, window)?;
    ripple_edit_tool(ui, runtime, window)?;
    sequence_in_out_lift_extract(ui, runtime, window)?;
    jkl_shuttle(ui, runtime)?;
    audio_scrubbing(ui, runtime, window)?;
    track_select_forward(ui, runtime, window)?;
    hand_tool(ui, runtime, window)?;
    super::speed_tests::exercise(ui, runtime, window)?;
    super::marquee_tests::exercise(ui, runtime, window)?;
    super::gap_selection::tests::exercise(ui, runtime, window)?;
    super::paste_attributes_tests::exercise(ui, runtime, window)?;
    super::sync_lock_tests::exercise(ui, runtime, window)?;
    super::trim_mode_tests::exercise(ui, runtime, window)?;
    super::track_heights::tests::exercise(ui, runtime, window)?;
    super::track_names_ui::tests::exercise(ui, runtime, window)?;
    super::clip_markers_tests::exercise(ui, runtime, window)?;
    super::frame_hold_tests::exercise(ui, runtime)?;
    super::blend_ui_tests::exercise(ui, runtime)?;
    super::clip_reverse_tests::exercise(ui, runtime)?;
    super::media_conform_tests::exercise(ui, runtime)?;
    super::image_sequence_import_tests::exercise(ui, runtime)?;
    super::captions_ui_tests::exercise(ui, runtime, window)?;
    super::transcription_ui_tests::exercise(ui, runtime)?;
    super::media_insight_tests::exercise(ui, runtime, window)?;
    super::transition_ui_tests::exercise(ui, runtime, window)?;
    super::loudness_ui_tests::exercise(ui, runtime)?;
    super::text_panel_tests::exercise(ui, runtime)?;
    super::effects_ui_tests::exercise(ui, runtime, window)?;
    super::effect_mask_tests::exercise(ui, runtime, window)?;
    super::effects_ui_tests::colour(ui, runtime, window)?;
    track_names_and_order(ui, runtime)
}

//! Checks for the conventions Studio shares with other editors
//! (`docs/development/UI_FAMILIARITY.md`). They run inside the offscreen
//! workspace test, which owns the Slint test platform.

use super::{NativeExportRuntime, PrismStudio};
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::TrackKind;
use slint::Model;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use slint::platform::{PointerEventButton, WindowEvent};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn click(window: &MinimalSoftwareWindow, x: f32, y: f32, button: PointerEventButton) {
    let position = slint::LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    draw(window, "TIMELINE_CLICKS");
}

pub(super) fn draw(window: &MinimalSoftwareWindow, snapshot: &str) {
    let (width, height) = (1440_u32, 900_u32);
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(width, height);
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), width as usize);
    });
    if let Some(directory) = std::env::var_os("PRISM_UI_SNAPSHOTS") {
        use std::io::Write;
        let path = std::path::Path::new(&directory).join(format!("{snapshot}-1440.ppm"));
        if let Ok(mut file) = std::fs::File::create(path) {
            let _ = write!(file, "P6\n{width} {height}\n255\n");
            let _ = file.write_all(buffer.as_bytes());
        }
    }
}

/// Real pointer clicks on the timeline: the right-click menu sits above each
/// clip but must let left clicks through, and opening it must not change the
/// selection.
fn timeline_clicks(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &MinimalSoftwareWindow,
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
    window.set_size(slint::PhysicalSize::new(1440, 900));
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    ui.set_inspector_open(true);
    ui.set_active_tool("V".into());
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_selected_clip_index(-1);
    draw(window, "TIMELINE_CLICKS");
    // At 1440 × 900 the V1 lane spans y 497–533 and the lanes run from
    // x ≈ 548 to 1383, so the halves meet near x 965 (TIMELINE_CLICKS
    // snapshot). Clicking each clip's middle also guards against a trim
    // handle covering it.
    let (first, second, lane) = (760.0, 1180.0, 515.0);
    click(window, second, lane, PointerEventButton::Left);
    assert_eq!(ui.get_selected_clip_index(), 1, "left click selects a clip");
    click(window, first, lane, PointerEventButton::Left);
    assert_eq!(ui.get_selected_clip_index(), 0);
    click(window, second, lane, PointerEventButton::Right);
    assert_eq!(
        ui.get_selected_clip_index(),
        0,
        "opening the menu does not select"
    );
    // Dismiss the menu by clicking empty timeline, then clicks work again.
    click(window, 700.0, 760.0, PointerEventButton::Left);
    draw(window, "TIMELINE_CLICKS");
    click(window, second, lane, PointerEventButton::Left);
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
    window: &MinimalSoftwareWindow,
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

pub(super) fn drag(window: &MinimalSoftwareWindow, from: (f32, f32), to: (f32, f32)) {
    let button = PointerEventButton::Left;
    let start = slint::LogicalPosition::new(from.0, from.1);
    window.dispatch_event(WindowEvent::PointerMoved { position: start });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button,
    });
    for step in 1..=4_u8 {
        let t = f32::from(step) / 4.0;
        let position =
            slint::LogicalPosition::new(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        window.dispatch_event(WindowEvent::PointerMoved { position });
        if step == 3 {
            draw(window, "DRAG");
        }
    }
    let end = slint::LogicalPosition::new(to.0, to.1);
    window.dispatch_event(WindowEvent::PointerReleased {
        position: end,
        button,
    });
    draw(window, "TIMELINE_CLICKS");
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
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(slint::PhysicalSize::new(1440, 900));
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
    // V2 is now the top row (y 497-533) and V1 the next (537-573).
    drag(window, (965.0, 555.0), (965.0, 515.0));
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
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(slint::PhysicalSize::new(1440, 900));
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
    drag(window, (120.0, 519.0), (1000.0, 250.0));
    assert_eq!(ui.get_timeline_clips().row_count(), clips);
    assert_eq!(ui.get_dragging_media(), -1);
    // Dropped on V2 (the top row, y 497-533) near the start.
    drag(window, (120.0, 519.0), (560.0, 515.0));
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
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(slint::PhysicalSize::new(1440, 900));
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
    // The cut is at x ≈ 965; drag the first clip's end 140 px (about 1/6 s) left.
    drag(window, (962.0, 515.0), (822.0, 515.0));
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
fn sequence_in_out_lift_extract(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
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

/// J plays backward (picture only), K stops, L plays forward; pressing L
/// again says faster speeds are not built.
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
    assert!(ui.invoke_edit_shortcut("l".into(), false, false, false));
    assert!(
        ui.get_feedback().contains("faster shuttle"),
        "{}",
        ui.get_feedback()
    );
    assert!(ui.invoke_edit_shortcut("k".into(), false, false, false));
    assert!(!ui.get_playing());
    Ok(())
}

/// Track Select Forward (A): pressing a clip selects it and everything after
/// it on every track, and the same drag moves them together.
fn track_select_forward(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(slint::PhysicalSize::new(1440, 900));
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
    // The middle piece spans x ≈ 757-965; drag it 84 px (about 0.1 s) right.
    drag(window, (861.0, 515.0), (945.0, 515.0));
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
fn hand_tool(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &MinimalSoftwareWindow) {
    window.set_size(slint::PhysicalSize::new(1440, 900));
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
    // Drag 200 px left across the clip: the view moves later in the sequence.
    drag(window, (1100.0, 515.0), (900.0, 515.0));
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
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &MinimalSoftwareWindow,
) -> TestResult {
    timeline_clicks(ui, runtime, window)?;
    add_and_delete_tracks(ui, runtime)?;
    move_clip_between_tracks(ui, runtime, window)?;
    drag_media_to_timeline(ui, runtime, window)?;
    ripple_edit_tool(ui, runtime, window)?;
    sequence_in_out_lift_extract(ui, runtime)?;
    jkl_shuttle(ui, runtime)?;
    track_select_forward(ui, runtime, window)?;
    hand_tool(ui, runtime, window);
    super::speed_tests::exercise(ui, runtime, window)?;
    super::marquee_tests::exercise(ui, runtime, window)?;
    super::paste_attributes_tests::exercise(ui, runtime, window)?;
    super::sync_lock_tests::exercise(ui, runtime, window)?;
    super::clip_markers_tests::exercise(ui, runtime, window)?;
    super::frame_hold_tests::exercise(ui, runtime)?;
    super::clip_reverse_tests::exercise(ui, runtime)?;
    super::captions_ui_tests::exercise(ui, runtime, window)?;
    super::effects_ui_tests::exercise(ui, runtime, window)?;
    track_names_and_order(ui, runtime)
}

//! Multicam in the running editor: New Multicam Source lines two camera
//! files up by In points (and reports timecode they lack), the source is
//! placed and dropped as one linked multicam clip, and Switch Angle, its
//! keys and the source's sound setting change it, each in one undo step.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::multicam_ui::{MULTICAM_DRAG, MulticamDraft, MulticamSync};
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_media_into_project,
};
use prism_commands::Command;
use prism_core::MediaAssetId;
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn seconds(value: i64, scale: u32) -> TestResult<RationalTime> {
    Ok(RationalTime::new(value, scale)?)
}

/// Two copies of the fixture, as two cameras, in a folder named `name`.
fn cameras(name: &str) -> TestResult<(PathBuf, PathBuf)> {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let folder =
        std::env::temp_dir().join(format!("prism-multicam-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let (front, side) = (folder.join("front.mp4"), folder.join("side.mp4"));
    std::fs::copy(&fixture, &front)?;
    std::fs::copy(&fixture, &side)?;
    Ok((front, side))
}

fn media_id(runtime: &NativeExportRuntime, path: &Path) -> TestResult<MediaAssetId> {
    let path = path.display().to_string();
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            project
                .media
                .values()
                .find(|asset| asset.source_path == path)
                .map(|asset| asset.id)
        })
        .ok_or_else(|| "media not imported".into())
}

/// The index of the multicam source named `name` in the Project panel.
fn source_index(runtime: &NativeExportRuntime, name: &str) -> TestResult<usize> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            project
                .multicam_sources()
                .position(|source| source.name == name)
        })
        .ok_or_else(|| format!("no source named {name}").into())
}

/// The multicam clips starting at `start`: kind, media and source start,
/// picture first.
fn multicam_clips(
    runtime: &NativeExportRuntime,
    start: RationalTime,
) -> Vec<(TrackKind, MediaAssetId, RationalTime)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    let mut clips: Vec<_> = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| track.clips.iter().map(move |clip| (track.kind, clip)))
        .filter(|(_, clip)| clip.timeline_start == start && project.clip_angle(clip.id).is_some())
        .map(|(kind, clip)| (kind, clip.media_id, clip.source_start))
        .collect();
    clips.sort_by_key(|clip| clip.0 == TrackKind::Audio);
    clips
}

/// Every clip starting at `start`, multicam or not: kind and media.
fn clips_at(runtime: &NativeExportRuntime, start: RationalTime) -> Vec<(TrackKind, MediaAssetId)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    let mut clips: Vec<_> = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| track.clips.iter().map(move |clip| (track.kind, clip)))
        .filter(|(_, clip)| clip.timeline_start == start)
        .map(|(kind, clip)| (kind, clip.media_id))
        .collect();
    clips.sort_by_key(|clip| clip.0 == TrackKind::Audio);
    clips
}

fn draft(angles: Vec<MediaAssetId>, sync: MulticamSync, name: &str) -> MulticamDraft {
    MulticamDraft {
        name: name.to_owned(),
        angles,
        sync,
        error: String::new(),
    }
}

fn open_editor(
    name: &str,
    front: &Path,
    side: &Path,
) -> TestResult<(PrismStudio, Rc<NativeExportRuntime>)> {
    set_active(None);
    let ui = PrismStudio::new()?;
    let mut project = Project::new("Multicam");
    insert_media_into_project(&mut project, front, seconds(1, 1)?, true)?;
    let path = std::env::temp_dir().join(format!(
        "prism-multicam-ui-{name}-{}.prism",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    runtime.commit_commands(
        &ui,
        vec![Command::ImportMedia {
            id: MediaAssetId::new(),
            source_path: side.display().to_string(),
        }],
        "Import",
    )?;
    Ok((ui, runtime))
}

/// Makes a source by In points marked at `front_in` and `side_in`.
fn make_source(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    (front, side): (MediaAssetId, MediaAssetId),
    (front_in, side_in): (RationalTime, RationalTime),
    name: &str,
) -> TestResult<usize> {
    runtime
        .multicam
        .in_points
        .borrow_mut()
        .insert(front, front_in);
    runtime
        .multicam
        .in_points
        .borrow_mut()
        .insert(side, side_in);
    *runtime.multicam.draft.borrow_mut() =
        Some(draft(vec![front, side], MulticamSync::InPoints, name));
    ui.invoke_command_invoked("multicam.create".into());
    source_index(runtime, name)
}

#[test]
fn new_multicam_source_lines_angles_up() -> TestResult {
    let (front_path, side_path) = cameras("new")?;
    let (ui, runtime) = open_editor("new", &front_path, &side_path)?;
    let (front, side) = (
        media_id(&runtime, &front_path)?,
        media_id(&runtime, &side_path)?,
    );
    let depth = runtime.undo.borrow().len();

    // The dialog starts from the selected media item.
    let selected = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media.keys().position(|id| *id == front))
        .ok_or("front is not listed")?;
    ui.set_selected_media_index(i32::try_from(selected)?);
    ui.invoke_command_invoked("multicam.new".into());
    let opened = runtime.multicam.draft.borrow().clone().ok_or("no dialog")?;
    assert_eq!(opened.angles, vec![front]);
    assert_eq!(opened.name, "Multicam 1");

    // By In points: the clap is at 0.4 s in front and 0.6 s in side, so
    // side started 0.2 s earlier. An angle with no In point is refused and
    // the dialog stays open to say so.
    runtime
        .multicam
        .in_points
        .borrow_mut()
        .insert(front, seconds(2, 5)?);
    *runtime.multicam.draft.borrow_mut() =
        Some(draft(vec![front, side], MulticamSync::InPoints, "Stage"));
    ui.invoke_command_invoked("multicam.create".into());
    let refused = runtime
        .multicam
        .draft
        .borrow()
        .clone()
        .ok_or("dialog closed")?;
    assert!(
        refused.error.contains("Angle 2 has no In point"),
        "{}",
        refused.error
    );
    runtime
        .multicam
        .in_points
        .borrow_mut()
        .insert(side, seconds(3, 5)?);
    ui.invoke_command_invoked("multicam.create".into());
    assert!(
        runtime.multicam.draft.borrow().is_none(),
        "{}",
        ui.get_feedback()
    );
    assert!(
        ui.get_feedback().starts_with("Made Stage: 2 angles"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo step");
    let delays: Vec<RationalTime> = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.multicam_sources().next().cloned())
        .map(|source| source.angles.iter().map(|angle| angle.delay).collect())
        .unwrap_or_default();
    assert_eq!(delays, vec![seconds(1, 5)?, RationalTime::ZERO]);

    // By timecode: these files have none, which the background job reports.
    *runtime.multicam.draft.borrow_mut() =
        Some(draft(vec![front, side], MulticamSync::Timecode, "Timed"));
    ui.invoke_command_invoked("multicam.create".into());
    assert!(
        ui.get_feedback()
            .starts_with("Lining up 2 angles by timecode"),
        "{}",
        ui.get_feedback()
    );
    let started = Instant::now();
    while runtime.multicam.sync.borrow().is_some() {
        runtime.poll_multicam_sync(&ui);
        if started.elapsed() > Duration::from_secs(30) {
            return Err("timecode took over 30 s".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        ui.get_feedback().contains("Angle 1 has no timecode"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "nothing added");

    runtime.apply_history(&ui, false)?;
    let left = runtime
        .project
        .borrow()
        .as_ref()
        .map_or(1, |project| project.multicam_sources().count());
    assert_eq!(left, 0, "Undo removes the source");
    Ok(())
}

#[test]
fn a_placed_source_switches_angle() -> TestResult {
    let (front_path, side_path) = cameras("switch")?;
    let (ui, runtime) = open_editor("switch", &front_path, &side_path)?;
    let (front, side) = (
        media_id(&runtime, &front_path)?,
        media_id(&runtime, &side_path)?,
    );
    let stage = make_source(
        &ui,
        &runtime,
        (front, side),
        (seconds(2, 5)?, seconds(3, 5)?),
        "Stage",
    )?;
    let depth = runtime.undo.borrow().len();

    // Insert at Playhead, at the sequence's end: angle 1's picture and
    // sound, linked, multicam.
    let at = seconds(1, 1)?;
    runtime.seek_time(&ui, at);
    assert_eq!(runtime.playhead.get(), at);
    ui.invoke_command_invoked(format!("multicam.insert.{stage}").into());
    assert!(
        ui.get_feedback().starts_with("Placed Stage"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, front, RationalTime::ZERO),
            (TrackKind::Audio, front, RationalTime::ZERO),
        ]
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo step");

    // Key 2 switches picture and sound to the same moment of side.
    runtime.seek_time(&ui, seconds(3, 2)?);
    assert!(ui.invoke_edit_shortcut("2".into(), false, false, false));
    assert_eq!(ui.get_feedback(), "Angle 2 · side.mp4");
    let moment = seconds(1, 5)?;
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, side, moment),
            (TrackKind::Audio, side, moment),
        ]
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one undo step");
    let menu = runtime
        .switch_angle_menu(&ui)
        .ok_or("no Switch Angle menu")?;
    assert_eq!(
        menu,
        (vec!["front.mp4".to_owned(), "side.mp4".to_owned()], 1)
    );
    ui.invoke_command_invoked("multicam.angle.2".into());
    assert_eq!(ui.get_feedback(), "Already on angle 2");
    ui.invoke_command_invoked("multicam.angle.3".into());
    assert_eq!(ui.get_feedback(), "Stage has 2 angles, not 3");

    // With the sound kept on angle 2, switching the picture leaves it.
    ui.invoke_command_invoked(format!("multicam.sound.{stage}.2").into());
    assert_eq!(ui.get_feedback(), "Stage's sound stays on angle 2");
    ui.invoke_command_invoked("multicam.angle.1".into());
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, front, RationalTime::ZERO),
            (TrackKind::Audio, side, moment),
        ]
    );

    // A source in use cannot be removed.
    ui.invoke_command_invoked(format!("multicam.remove.{stage}").into());
    assert!(
        ui.get_feedback()
            .contains("Clips on the timeline still use"),
        "{}",
        ui.get_feedback()
    );

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(&ui, false)?;
    }
    assert!(multicam_clips(&runtime, at).is_empty());
    Ok(())
}

#[test]
fn a_dropped_source_starts_where_every_angle_records() -> TestResult {
    let (front_path, side_path) = cameras("drop")?;
    let (ui, runtime) = open_editor("drop", &front_path, &side_path)?;
    let (front, side) = (
        media_id(&runtime, &front_path)?,
        media_id(&runtime, &side_path)?,
    );
    // Side's clap is earlier in its file, so side started recording later.
    let late = make_source(
        &ui,
        &runtime,
        (front, side),
        (seconds(3, 5)?, seconds(2, 5)?),
        "Late",
    )?;
    let depth = runtime.undo.borrow().len();

    // Dropped at the end of the one-second sequence, on the first row.
    ui.invoke_media_dropped(MULTICAM_DRAG + i32::try_from(late)?, 1.0, 0);
    let at = seconds(1, 1)?;
    assert_eq!(
        multicam_clips(&runtime, at).len(),
        2,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo step");

    // It starts where side was recording too, so angle 2 plays from side's
    // first moment.
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, front, seconds(1, 5)?),
            (TrackKind::Audio, front, seconds(1, 5)?),
        ]
    );
    runtime.seek_time(&ui, seconds(3, 2)?);
    ui.invoke_command_invoked("multicam.angle.2".into());
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, side, RationalTime::ZERO),
            (TrackKind::Audio, side, RationalTime::ZERO),
        ],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one undo step");

    // With its sound kept on angle 2, the source is placed from where side
    // was recording too, with side's sound.
    ui.invoke_command_invoked(format!("multicam.sound.{late}.2").into());
    let later = seconds(9, 5)?;
    runtime.seek_time(&ui, later);
    assert_eq!(runtime.playhead.get(), later, "the sequence's end");
    ui.invoke_command_invoked(format!("multicam.insert.{late}").into());
    assert_eq!(
        clips_at(&runtime, later),
        vec![(TrackKind::Video, front), (TrackKind::Audio, side)]
    );
    let starts: Vec<RationalTime> = runtime
        .project
        .borrow()
        .as_ref()
        .map(|project| {
            project
                .sequences
                .values()
                .flat_map(|sequence| &sequence.tracks)
                .flat_map(|track| &track.clips)
                .filter(|clip| clip.timeline_start == later)
                .map(|clip| clip.source_start)
                .collect()
        })
        .unwrap_or_default();
    assert!(starts.contains(&seconds(1, 5)?), "{starts:?}");
    assert!(starts.contains(&RationalTime::ZERO), "{starts:?}");
    Ok(())
}

#[test]
fn the_window_lists_sources_shows_the_dialog_and_takes_angle_keys() -> TestResult {
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use egui::{Key, Modifiers};
    let (front_path, side_path) = cameras("window")?;
    let (ui, runtime) = open_editor("window", &front_path, &side_path)?;
    let (front, side) = (
        media_id(&runtime, &front_path)?,
        media_id(&runtime, &side_path)?,
    );
    let stage = make_source(
        &ui,
        &runtime,
        (front, side),
        (seconds(2, 5)?, seconds(3, 5)?),
        "Stage",
    )?;
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_browser_tab("Media".into());
    window.draw("multicam-panel")?;

    ui.invoke_command_invoked("multicam.new".into());
    runtime.multicam.in_points.borrow_mut().remove(&side);
    if let Some(open) = runtime.multicam.draft.borrow_mut().as_mut() {
        open.angles = vec![side, front];
        open.sync = MulticamSync::InPoints;
    }
    ui.invoke_command_invoked("multicam.create".into());
    window.draw("multicam-dialog")?;
    assert!(
        runtime
            .multicam
            .draft
            .borrow()
            .as_ref()
            .is_some_and(|open| open.error.starts_with("Angle 1 has no In point")),
        "the dialog stays open with the reason"
    );
    window.key(Key::Num2, Modifiers::NONE)?;
    assert!(
        runtime.multicam.draft.borrow().is_some(),
        "keys stay with the dialog"
    );
    window.key(Key::Escape, Modifiers::NONE)?;
    assert!(
        runtime.multicam.draft.borrow().is_none(),
        "Escape closes it"
    );

    let at = seconds(1, 1)?;
    runtime.seek_time(&ui, at);
    ui.invoke_command_invoked(format!("multicam.insert.{stage}").into());
    runtime.seek_time(&ui, seconds(3, 2)?);
    window.key(Key::Num2, Modifiers::NONE)?;
    assert_eq!(ui.get_feedback(), "Angle 2 · side.mp4");
    window.draw("multicam-switched")?;
    Ok(())
}

/// Polls the angle grid until its frames for the playhead are in.
fn wait_for_grid(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let started = Instant::now();
    loop {
        runtime.poll_multicam_grid(ui);
        if !runtime.angle_grid_busy() && runtime.angle_tiles().is_some() {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(30) {
            return Err("the angle grid took over 30 s".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_angle_grid_shows_every_angle_and_cuts_during_playback() -> TestResult {
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use crate::native_ui::multicam_grid::AngleTile;
    let (front_path, side_path) = cameras("grid")?;
    let (ui, runtime) = open_editor("grid", &front_path, &side_path)?;
    let (front, side) = (
        media_id(&runtime, &front_path)?,
        media_id(&runtime, &side_path)?,
    );
    let stage = make_source(
        &ui,
        &runtime,
        (front, side),
        (seconds(2, 5)?, seconds(3, 5)?),
        "Stage",
    )?;
    let window = TestWindow::new(&ui, &runtime)?;
    let at = seconds(1, 1)?;
    runtime.seek_time(&ui, at);
    ui.invoke_command_invoked(format!("multicam.insert.{stage}").into());
    let depth = runtime.undo.borrow().len();

    // Half a second into the clip, both angles have a frame.
    runtime.seek_time(&ui, seconds(3, 2)?);
    wait_for_grid(&ui, &runtime)?;
    let tiles = runtime.angle_tiles().ok_or("no grid")?;
    assert_eq!(tiles.len(), 2);
    assert!(
        tiles
            .iter()
            .all(|tile| matches!(tile, AngleTile::Frame(image) if image.pixels().is_some())),
        "every angle decoded"
    );
    window.draw("multicam-grid")?;
    let probe = window.probe();
    assert_eq!(probe.angle_tiles.len(), 2, "two tiles drawn");
    let (program, grid) = (
        probe.program.ok_or("no Program monitor")?,
        probe.angle_tiles[1],
    );
    assert!(
        program.contains_rect(grid) && grid.right() <= program.center().x,
        "the grid fills the left of Program, beside the picture"
    );

    // Paused, clicking angle 2 switches the whole clip.
    window.click(probe.angle_tiles[1].center())?;
    assert_eq!(ui.get_feedback(), "Angle 2 · side.mp4");
    let moment = seconds(1, 5)?;
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, side, moment),
            (TrackKind::Audio, side, moment),
        ]
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);

    // Playing, clicking angle 1 cuts to it at the playhead's frame.
    runtime.playing.set(true);
    window.draw("multicam-grid-playing")?;
    window.click(window.probe().angle_tiles[0].center())?;
    runtime.playing.set(false);
    assert!(
        ui.get_feedback()
            .starts_with("Cut to angle 1 · front.mp4 at"),
        "{}",
        ui.get_feedback()
    );
    let cut = seconds(3, 2)?.snap_to_grid(runtime.frame_duration())?;
    assert_eq!(
        multicam_clips(&runtime, at),
        vec![
            (TrackKind::Video, side, moment),
            (TrackKind::Audio, side, moment),
        ],
        "before the cut"
    );
    let into = cut.checked_sub(at)?;
    assert_eq!(
        multicam_clips(&runtime, cut),
        vec![
            (TrackKind::Video, front, into),
            (TrackKind::Audio, front, into),
        ],
        "after the cut, the same moment of front"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one undo step");
    runtime.apply_history(&ui, false)?;
    assert!(
        multicam_clips(&runtime, cut).is_empty(),
        "Undo removes the cut"
    );

    // View › Multicam Angles in Program hides the grid.
    ui.invoke_command_invoked("multicam.toggle_grid".into());
    assert!(runtime.angle_tiles().is_none());
    window.draw("multicam-grid-hidden")?;
    assert!(window.probe().angle_tiles.is_empty());
    Ok(())
}

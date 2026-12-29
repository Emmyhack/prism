//! Extend Edit (#692): the selected clip's nearest edge moves to the
//! playhead, rolling with a touching clip, taking its linked sound along,
//! within the media, as one undoable step; in Trim mode the open edit
//! moves.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{NativeExportRuntime, PrismStudio, append_source_commands};
use prism_commands::{Command, CommandEngine};
use prism_project::Project;
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn half(seconds: i64) -> TestResult<RationalTime> {
    Ok(RationalTime::new(seconds, 2)?)
}

/// A 10 s source appended `count` times as 2 s pieces from 2 s in: linked
/// picture and sound, V1 then A1, each clip at (2 × n, source 2 s).
fn fixture(name: &str, count: usize) -> TestResult<(PrismStudio, NativeExportRuntime)> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-extend-edit-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Extend Edit");
    let media = folder.join("interview.mp4");
    insert_media_into_project(&mut project, &media, s(10), true)?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    for _ in 0..count {
        let append = append_source_commands(&project, media_id, s(2), s(2))?;
        CommandEngine::execute_transaction(&mut project, "Append", append)?;
    }
    // Importing places the whole source first; only the
    // pieces are wanted, so it goes and they close up to 0 s.
    let whole = {
        let sequence = project.active_sequence().ok_or("sequence")?;
        let track = sequence.tracks.first().ok_or("V1")?;
        Command::RippleDelete {
            sequence_id: sequence.id,
            track_id: track.id,
            clip_id: track.clips.first().ok_or("clip")?.id,
        }
    };
    CommandEngine::execute_transaction(&mut project, "Clear", vec![whole])?;
    let path = folder.join("extend.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = NativeExportRuntime::new(Some(project), Some(path));
    // The file's length, as probing a real 10 s file gives it.
    runtime
        .source_lengths
        .borrow_mut()
        .insert(media.to_string_lossy().into_owned(), Some(s(10)));
    Ok((ui, runtime))
}

/// Every clip as (timeline start, source start, source duration): V1's,
/// then A1's.
fn clips(runtime: &NativeExportRuntime) -> Vec<[RationalTime; 3]> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .map(|sequence| {
            sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .map(|clip| [clip.timeline_start, clip.source_start, clip.source_duration])
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_nearest_edge_trims_or_rolls_to_the_playhead() -> TestResult {
    let (ui, runtime) = fixture("edges", 2)?;
    assert_eq!(clips(&runtime).len(), 4, "two linked pairs");
    let depth = runtime.undo.borrow().len();

    // Nothing selected and no Trim mode: refused.
    ui.set_selected_clip_index(-1);
    runtime.playhead.set(s(5));
    assert!(runtime.extend_edit(&ui).is_err());

    // The second clip (2 s to 4 s) with the playhead at 5 s: its out point
    // moves out, nothing touches it there, and its sound follows.
    ui.set_selected_clip_index(1);
    runtime.extend_edit(&ui).map_err(|error| error.clone())?;
    let after = clips(&runtime);
    assert_eq!(after[1], [s(2), s(2), s(3)], "{after:?}");
    assert_eq!(after[3], [s(2), s(2), s(3)], "the linked sound follows");
    assert_eq!(after[0], [s(0), s(2), s(2)], "the first clip stays");
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // At 1.5 s the in point is nearer and the first clip touches it: a roll.
    runtime.playhead.set(half(3)?);
    runtime.extend_edit(&ui).map_err(|error| error.clone())?;
    let rolled = clips(&runtime);
    assert_eq!(rolled[0], [s(0), s(2), half(3)?], "{rolled:?}");
    assert_eq!(rolled[1], [half(3)?, half(3)?, half(7)?]);
    assert_eq!(rolled[2], [s(0), s(2), half(3)?], "sound rolls too");
    assert_eq!(rolled[3], [half(3)?, half(3)?, half(7)?]);
    assert_eq!(runtime.undo.borrow().len(), depth + 2);

    // The edge already at the playhead: nothing to do.
    assert!(runtime.extend_edit(&ui).is_err());

    // Past the end of the 10 s file: refused, unchanged.
    runtime.playhead.set(s(20));
    let refused = runtime.extend_edit(&ui).err().ok_or("past the media")?;
    assert!(refused.contains("Not enough media"), "{refused}");
    assert_eq!(clips(&runtime), rolled);

    // Before the file's first frame: refused.
    let (ui_single, single) = fixture("media", 1)?;
    ui_single.set_selected_clip_index(0);
    // Its source starts at 2 s, so its in point can go back 2 s at most:
    // move the clip later first.
    let place = {
        let project = single.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("sequence")?;
        let track = sequence.tracks.first().ok_or("V1")?;
        Command::MoveClip {
            sequence_id: sequence.id,
            track_id: track.id,
            clip_id: track.clips.first().ok_or("clip")?.id,
            timeline_start: s(5),
        }
    };
    single.commit_commands(&ui_single, vec![place], "Move")?;
    single.playhead.set(s(2));
    let early = single
        .extend_edit(&ui_single)
        .err()
        .ok_or("before the media")?;
    assert!(early.contains("before the clip's first frame"), "{early}");
    single.playhead.set(s(3));
    single
        .extend_edit(&ui_single)
        .map_err(|error| error.clone())?;
    assert_eq!(clips(&single)[0], [s(3), s(0), s(4)]);
    Ok(())
}

#[test]
fn a_faster_clip_trims_its_source_at_its_speed() -> TestResult {
    let (ui, runtime) = fixture("speed", 1)?;
    let speed = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("sequence")?;
        let track = sequence.tracks.first().ok_or("V1")?;
        Command::SetClipSpeed {
            sequence_id: sequence.id,
            track_id: track.id,
            clip_id: track.clips.first().ok_or("clip")?.id,
            speed: s(2),
        }
    };
    runtime.commit_commands(&ui, vec![speed], "Speed")?;
    // 2 s of source at double speed lasts 1 s; extending its out point to
    // 2 s plays 2 s more source.
    ui.set_selected_clip_index(0);
    runtime.playhead.set(s(2));
    runtime.extend_edit(&ui).map_err(|error| error.clone())?;
    assert_eq!(clips(&runtime)[0], [s(0), s(2), s(4)]);
    Ok(())
}

#[test]
fn trim_mode_moves_its_edit_to_the_playhead() -> TestResult {
    let (ui, runtime) = fixture("trim", 2)?;
    runtime.playhead.set(s(2));
    runtime.trim_command("timeline.trim_mode", &ui)?;
    runtime.trim_command("trim.side.out", &ui)?;
    // Ripple out to 3 s: the first clip lasts 3 s and the second follows.
    runtime.playhead.set(s(3));
    runtime.extend_edit(&ui).map_err(|error| error.clone())?;
    let after = clips(&runtime);
    assert_eq!(after[0], [s(0), s(2), s(3)], "{after:?}");
    assert_eq!(after[1][0], s(3), "the second clip ripples later");
    let edit = runtime
        .trim
        .borrow()
        .as_ref()
        .map(|session| session.edit.time)
        .ok_or("Trim mode closed")?;
    assert_eq!(edit, s(3), "Trim mode follows the edit");
    runtime.exit_trim_mode(&ui);
    Ok(())
}

#[test]
fn an_edge_does_not_run_into_a_clip_that_does_not_touch() -> TestResult {
    let (ui, runtime) = fixture("overlap", 2)?;
    // Leave a gap: the second clip moves to 5 s.
    let gap = {
        let project = runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("sequence")?;
        let track = sequence.tracks.first().ok_or("V1")?;
        Command::MoveClip {
            sequence_id: sequence.id,
            track_id: track.id,
            clip_id: track.clips.get(1).ok_or("clip")?.id,
            timeline_start: s(5),
        }
    };
    runtime.commit_commands(&ui, vec![gap], "Move")?;
    let before = clips(&runtime);
    ui.set_selected_clip_index(0);
    runtime.playhead.set(s(6));
    assert!(runtime.extend_edit(&ui).is_err(), "{:?}", clips(&runtime));
    assert_eq!(clips(&runtime), before);
    Ok(())
}

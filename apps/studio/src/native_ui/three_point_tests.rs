//! Three- and four-point editing through Overwrite and Insert (#694).

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{NativeExportRuntime, PrismStudio, SourceEditMode};
use prism_project::Project;
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// A 10 s linked source, placed whole at 0 s, chosen in the Source monitor.
fn fixture(name: &str) -> TestResult<(PrismStudio, NativeExportRuntime)> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-three-point-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Three point");
    let media = folder.join("interview.mp4");
    insert_media_into_project(&mut project, &media, s(10), true)?;
    let path = folder.join("three-point.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = NativeExportRuntime::new(Some(project), Some(path));
    runtime
        .source_lengths
        .borrow_mut()
        .insert(media.to_string_lossy().into_owned(), Some(s(10)));
    ui.set_selected_media_index(0);
    ui.set_source_ready(true);
    runtime.source_duration.set(s(10));
    Ok((ui, runtime))
}

/// Marks source In and Out as the Source monitor does.
fn mark_source(runtime: &NativeExportRuntime, start: i64, end: i64, out_marked: bool) {
    runtime.source_in.set(s(start));
    runtime.source_out.set(s(end));
    runtime.source_out_marked.set(out_marked);
}

/// Every clip that starts at or after 10 s, V1's then A1's, as (start,
/// source start, source duration, speed, timeline end).
fn new_clips(runtime: &NativeExportRuntime) -> TestResult<Vec<[RationalTime; 5]>> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("sequence")?;
    let mut found = Vec::new();
    for clip in sequence.tracks.iter().flat_map(|track| &track.clips) {
        if clip.timeline_start >= s(10) {
            found.push([
                clip.timeline_start,
                clip.source_start,
                clip.source_duration,
                clip.speed,
                clip.timeline_end()?,
            ]);
        }
    }
    Ok(found)
}

#[test]
fn four_marks_fit_the_source_to_the_sequence_range() -> TestResult {
    let (ui, runtime) = fixture("fit")?;
    let depth = runtime.undo.borrow().len();
    // 6 s of source into 4 s of sequence: 150%.
    mark_source(&runtime, 2, 8, true);
    runtime.sequence_in.set(Some(s(12)));
    runtime.sequence_out.set(Some(s(16)));
    runtime.edit_source(&ui, SourceEditMode::from(true))?;
    let fitted = [s(12), s(2), s(6), RationalTime::new(3, 2)?, s(16)];
    assert_eq!(
        new_clips(&runtime)?,
        vec![fitted, fitted],
        "picture and sound"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");
    assert_eq!(runtime.playhead.get(), s(16));
    assert_eq!(ui.get_feedback().as_str(), "Fit to Fill at 150%");

    // Slower: 2 s into 4 s is 50%, inserted.
    runtime.apply_history(&ui, false)?;
    mark_source(&runtime, 2, 4, true);
    runtime.edit_source(&ui, SourceEditMode::from(false))?;
    let slow = [s(12), s(2), s(2), RationalTime::new(1, 2)?, s(16)];
    assert_eq!(new_clips(&runtime)?, vec![slow, slow]);

    // Past 1000%: refused, nothing changes.
    runtime.apply_history(&ui, false)?;
    runtime.sequence_out.set(Some(RationalTime::new(25, 2)?));
    mark_source(&runtime, 0, 6, true);
    let refused = runtime
        .edit_source(&ui, SourceEditMode::from(true))
        .err()
        .ok_or("1200% is refused")?;
    assert!(refused.contains("10% to 1000%"), "{refused}");
    assert!(new_clips(&runtime)?.is_empty());
    Ok(())
}

#[test]
fn three_marks_place_by_the_sequence_marks() -> TestResult {
    let (ui, runtime) = fixture("three")?;
    // Sequence Out alone: back-timed to end at 20 s.
    mark_source(&runtime, 2, 5, false);
    runtime.sequence_out.set(Some(s(20)));
    runtime.edit_source(&ui, SourceEditMode::from(true))?;
    let normal = RationalTime::from_integer(1);
    let backtimed = [s(17), s(2), s(3), normal, s(20)];
    assert_eq!(new_clips(&runtime)?, vec![backtimed, backtimed]);
    runtime.apply_history(&ui, false)?;

    // In and Out with source Out unmarked: the sequence range from source
    // In.
    mark_source(&runtime, 1, 10, false);
    runtime.sequence_in.set(Some(s(12)));
    runtime.sequence_out.set(Some(s(15)));
    runtime.edit_source(&ui, SourceEditMode::from(true))?;
    let filled = [s(12), s(1), s(3), normal, s(15)];
    assert_eq!(new_clips(&runtime)?, vec![filled, filled]);
    runtime.apply_history(&ui, false)?;

    // In alone: from In, the source range's length.
    runtime.sequence_out.set(None);
    mark_source(&runtime, 4, 6, true);
    runtime.edit_source(&ui, SourceEditMode::from(true))?;
    let from_in = [s(12), s(4), s(2), normal, s(14)];
    assert_eq!(new_clips(&runtime)?, vec![from_in, from_in]);
    Ok(())
}

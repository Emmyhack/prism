//! Replace Edit (#696): a clip and its linked sound play other media, from
//! source In or matching the Source monitor's frame to the playhead, as one
//! undoable step, refused when the media lacks a stream or a frame.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::project_edit::{insert_media_into_project, insert_stream_media_into_project};
use crate::native_ui::{NativeExportRuntime, PrismStudio};
use prism_core::MediaAssetId;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::Path;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

struct Fixture {
    ui: PrismStudio,
    runtime: NativeExportRuntime,
    /// The 10 s take on the timeline at 0 s, picture and sound.
    take: MediaAssetId,
    /// A 20 s alternative take, picture and sound.
    alternative: MediaAssetId,
    /// A 20 s picture without sound.
    silent: MediaAssetId,
}

fn media_id(project: &Project, path: &Path) -> TestResult<MediaAssetId> {
    Ok(project
        .media
        .values()
        .find(|asset| Path::new(&asset.source_path) == path)
        .ok_or("media")?
        .id)
}

fn fixture(name: &str) -> TestResult<Fixture> {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-replace-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Replace");
    let (take, alternative, silent) = (
        folder.join("take.mp4"),
        folder.join("alternative.mp4"),
        folder.join("silent.mp4"),
    );
    insert_media_into_project(&mut project, &take, s(10), true)?;
    insert_media_into_project(&mut project, &alternative, s(20), true)?;
    insert_stream_media_into_project(&mut project, &silent, s(20), true, false, None)?;
    let ids = (
        media_id(&project, &take)?,
        media_id(&project, &alternative)?,
        media_id(&project, &silent)?,
    );
    let path = folder.join("replace.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = NativeExportRuntime::new(Some(project), Some(path));
    for (file, length) in [(&take, 10), (&alternative, 20), (&silent, 20)] {
        runtime
            .source_lengths
            .borrow_mut()
            .insert(file.to_string_lossy().into_owned(), Some(s(length)));
    }
    Ok(Fixture {
        ui,
        runtime,
        take: ids.0,
        alternative: ids.1,
        silent: ids.2,
    })
}

impl Fixture {
    /// Opens `media` in the Source monitor.
    fn source(&self, media: MediaAssetId) -> TestResult {
        let index = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media.keys().position(|id| *id == media))
            .ok_or("media")?;
        self.ui.set_selected_media_index(i32::try_from(index)?);
        self.ui.set_source_ready(true);
        Ok(())
    }

    /// The clips at 0 s, picture then sound, as (media, source start,
    /// source duration, timeline start).
    fn first_pair(&self) -> TestResult<Vec<(MediaAssetId, [RationalTime; 3])>> {
        let project = self.runtime.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .ok_or("sequence")?;
        Ok(sequence
            .tracks
            .iter()
            .filter_map(|track| track.clips.first())
            .map(|clip| {
                (
                    clip.media_id,
                    [clip.source_start, clip.source_duration, clip.timeline_start],
                )
            })
            .collect())
    }
}

#[test]
fn replace_from_the_source_monitor_keeps_the_clip_in_place() -> TestResult {
    let fixture = fixture("source")?;
    let (ui, runtime) = (&fixture.ui, &fixture.runtime);
    assert!(
        fixture
            .first_pair()?
            .iter()
            .all(|(media, _)| *media == fixture.take)
    );
    let depth = runtime.undo.borrow().len();
    ui.set_selected_clip_index(0);
    fixture.source(fixture.alternative)?;

    // From source In: 3 s in, the same 10 s at the same place, with sound.
    runtime.source_in.set(s(3));
    runtime.handle("clip.replace_source", ui)?;
    let replaced = (fixture.alternative, [s(3), s(10), s(0)]);
    assert_eq!(fixture.first_pair()?, vec![replaced, replaced]);
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // Match Frame: the Source frame at 9 s lands at the playhead, 4 s in.
    runtime.apply_history(ui, false)?;
    // Undo clears the selection.
    ui.set_selected_clip_index(0);
    runtime.source_position.set(s(9));
    runtime.playhead.set(s(4));
    runtime.handle("clip.replace_source_match", ui)?;
    let matched = (fixture.alternative, [s(5), s(10), s(0)]);
    assert_eq!(fixture.first_pair()?, vec![matched, matched]);
    runtime.apply_history(ui, false)?;
    // Undo clears the selection.
    ui.set_selected_clip_index(0);

    // Refusals leave the clip as it was.
    let before = fixture.first_pair()?;
    runtime.playhead.set(s(50));
    let off = runtime
        .replace_from_source(ui, true)
        .err()
        .ok_or("off the clip")?;
    assert!(off.contains("over the clip"), "{off}");
    runtime.playhead.set(s(1));
    runtime.source_position.set(RationalTime::ZERO);
    let early = runtime
        .replace_from_source(ui, true)
        .err()
        .ok_or("too early")?;
    assert!(early.contains("Not enough media"), "{early}");
    runtime.source_in.set(s(15));
    let late = runtime
        .replace_from_source(ui, false)
        .err()
        .ok_or("too late")?;
    assert!(late.contains("Not enough media"), "{late}");
    fixture.source(fixture.silent)?;
    runtime.source_in.set(RationalTime::ZERO);
    let silent = runtime
        .replace_from_source(ui, false)
        .err()
        .ok_or("no sound")?;
    assert!(silent.contains("no sound"), "{silent}");
    assert_eq!(fixture.first_pair()?, before);
    Ok(())
}

#[test]
fn a_dropped_project_item_replaces_the_clip_from_its_start() -> TestResult {
    let fixture = fixture("dropped")?;
    let (ui, runtime) = (&fixture.ui, &fixture.runtime);
    ui.set_selected_clip_index(0);
    fixture.source(fixture.alternative)?;
    runtime.handle("clip.replace_dropped", ui)?;
    let replaced = (fixture.alternative, [s(0), s(10), s(0)]);
    assert_eq!(fixture.first_pair()?, vec![replaced, replaced]);
    Ok(())
}

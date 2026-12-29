//! Multi-track trim (#704): Trim mode trims the edit at the same time on
//! every targeted track, rippling later material once, and rolls each track,
//! one undoable step each.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// Unlinked clips, sync-lock on:
/// - V1: P 0-4, Q 4-8
/// - A1: R 0-4, S 4-8
/// - A2: T 0-6, U 6-10 (no edit at 4 s)
struct Fixture {
    ui: PrismStudio,
    runtime: Rc<NativeExportRuntime>,
    tracks: [TrackId; 3],
    clips: [ClipId; 6],
}

fn fixture(name: &str) -> TestResult<Fixture> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-multi-trim-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Multi-track trim");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
    let clips = [(); 6].map(|()| ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: folder.join("shot.mov").to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (index, id) in tracks.iter().enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *id,
            kind: if index == 0 {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
    }
    let layout = [
        (0, 0, 4),
        (0, 4, 4),
        (1, 0, 4),
        (1, 4, 4),
        (2, 0, 6),
        (2, 6, 4),
    ];
    for (clip, (track, start, length)) in clips.iter().zip(layout) {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[track],
            id: *clip,
            media_id,
            timeline_start: s(start),
            source_start: s(2),
            source_duration: s(length),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    let path = folder.join("trim.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    Ok(Fixture {
        ui,
        runtime,
        tracks,
        clips,
    })
}

impl Fixture {
    fn target(&self, tracks: &[usize]) {
        let text = tracks
            .iter()
            .map(|index| self.tracks[*index].as_uuid().to_string())
            .collect::<Vec<_>>()
            .join(",");
        self.ui.set_track_targets(text.into());
    }

    /// (start, length) of clip `index`.
    fn clip(&self, index: usize) -> TestResult<(RationalTime, RationalTime)> {
        let project = self.runtime.project.borrow();
        let clip = project
            .as_ref()
            .ok_or("project")?
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == self.clips[index])
            .ok_or("clip")?;
        Ok((clip.timeline_start, clip.timeline_duration()?))
    }

    fn run(&self, command: &str) -> TestResult {
        self.runtime.handle(command, &self.ui)?;
        Ok(())
    }
}

const P: usize = 0;
const Q: usize = 1;
const R: usize = 2;
const S: usize = 3;
const T: usize = 4;
const U: usize = 5;

#[test]
fn trim_mode_trims_the_edit_on_every_targeted_track() -> TestResult {
    let fixture = fixture("ripple")?;
    fixture.target(&[0, 1, 2]);
    fixture.runtime.playhead.set(s(4));
    fixture.run("timeline.trim_mode")?;
    assert_eq!(
        fixture.runtime.trim_tracks().as_deref(),
        Some("V1 · A1"),
        "A2 has no edit at 4 s"
    );
    let depth = fixture.runtime.undo.borrow().len();

    // Ripple the out points a second later: both tails grow, and later
    // material moves once.
    fixture.run("trim.side.out")?;
    fixture.runtime.playhead.set(s(5));
    fixture.run("timeline.extend_edit")?;
    assert_eq!(fixture.clip(P)?, (s(0), s(5)));
    assert_eq!(fixture.clip(R)?, (s(0), s(5)));
    assert_eq!(fixture.clip(Q)?.0, s(5));
    assert_eq!(fixture.clip(S)?.0, s(5));
    assert_eq!(fixture.clip(U)?.0, s(7), "sync-locked A2 moved once");
    assert_eq!(fixture.clip(T)?, (s(0), s(6)), "straddling clip stays");
    assert_eq!(
        fixture.runtime.trim.borrow().as_ref().map(|t| t.also.len()),
        Some(1),
        "the companion edit followed"
    );

    // Roll both edits back two seconds: no ripple.
    fixture.run("trim.side.roll")?;
    fixture.runtime.playhead.set(s(3));
    fixture.run("timeline.extend_edit")?;
    assert_eq!(fixture.clip(P)?, (s(0), s(3)));
    assert_eq!(fixture.clip(R)?, (s(0), s(3)));
    assert_eq!(fixture.clip(Q)?, (s(3), s(6)));
    assert_eq!(fixture.clip(S)?, (s(3), s(6)));
    assert_eq!(fixture.clip(U)?.0, s(7));
    // A frame step trims both too.
    fixture.run("trim.forward")?;
    let frame = fixture.runtime.frame_duration();
    assert_eq!(fixture.clip(P)?.1, s(3).checked_add(frame)?);
    assert_eq!(fixture.clip(R)?.1, s(3).checked_add(frame)?);
    assert_eq!(
        fixture.runtime.undo.borrow().len(),
        depth + 3,
        "one step each"
    );
    Ok(())
}

#[test]
fn untargeted_tracks_are_left_alone() -> TestResult {
    let fixture = fixture("single")?;
    fixture.target(&[0]);
    fixture.runtime.playhead.set(s(4));
    fixture.run("timeline.trim_mode")?;
    assert_eq!(fixture.runtime.trim_tracks(), None);
    fixture.run("trim.side.in")?;
    fixture.run("trim.forward_many")?;
    // V1's incoming clip loses five frames; A1's edit is untouched.
    assert!(fixture.clip(Q)?.1 < s(4));
    assert_eq!(fixture.clip(S)?, (s(4), s(4)));
    Ok(())
}

#[test]
fn dragging_in_the_two_up_trims() -> TestResult {
    use crate::native_ui::egui_ui::test_window::TestWindow;
    let fixture = fixture("drag")?;
    fixture.target(&[0]);
    let window = TestWindow::new(&fixture.ui, &fixture.runtime)?;
    window.set_size(1440, 900);
    fixture.ui.set_active_workspace("EDIT".into());
    fixture.runtime.playhead.set(s(4));
    fixture.run("timeline.trim_mode")?;
    window.draw("TRIM_DRAG")?;
    let [outgoing, incoming] = window.probe().trim_pictures;
    let (outgoing, incoming) = (outgoing.ok_or("outgoing")?, incoming.ok_or("incoming")?);
    let depth = fixture.runtime.undo.borrow().len();
    let frame = fixture.runtime.frame_duration();
    let frames = |count: i64| frame.checked_mul_i64(count);

    // 60 points right on the outgoing picture: its out point ten frames
    // later, rippled.
    let from = outgoing.center();
    window.drag(from, from + egui::vec2(60.0, 0.0))?;
    assert_eq!(
        fixture.clip(P)?.1,
        s(4).checked_add(frames(10)?)?,
        "{}",
        fixture.ui.get_feedback()
    );
    assert_eq!(
        fixture.clip(Q)?.0,
        s(4).checked_add(frames(10)?)?,
        "rippled"
    );
    assert_eq!(fixture.runtime.undo.borrow().len(), depth + 1);

    // 30 points left on the incoming picture: its in point five frames
    // earlier.
    let length = fixture.clip(Q)?.1;
    let from = incoming.center();
    window.drag(from, from - egui::vec2(30.0, 0.0))?;
    assert_eq!(fixture.clip(Q)?.1, length.checked_add(frames(5)?)?);
    assert_eq!(fixture.runtime.undo.borrow().len(), depth + 2);

    // A click still only picks the side.
    window.click(outgoing.center())?;
    assert_eq!(fixture.runtime.undo.borrow().len(), depth + 2);
    assert_eq!(
        fixture.runtime.trim.borrow().as_ref().map(|t| t.side),
        Some(crate::native_ui::trim_mode::TrimSide::Out)
    );
    Ok(())
}

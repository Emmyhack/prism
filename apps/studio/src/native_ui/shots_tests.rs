//! The Shots panel (#729): the sequence's shots in timeline order, a card
//! each in a real window; a click goes to the shot; Copy Grade and Paste
//! Grade move colour effects between shots in one undoable step, keeping
//! the others; and a real render gives each shot its graded frame.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::shots::{is_grade, shots};
use crate::native_ui::{NativeExportRuntime, PrismStudio, bind_editor_callbacks};
use prism_commands::Command;
use prism_project::{Project, VIDEO_EFFECTS, VideoEffect};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn grade_names(runtime: &NativeExportRuntime, index: i32) -> Vec<&'static str> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    let Some(shot) = shots(project, runtime.frame_rate())
        .into_iter()
        .find(|shot| shot.index == index)
    else {
        return Vec::new();
    };
    project
        .clip_effects(shot.clip.clip_id)
        .iter()
        .map(|effect| effect.kind.name())
        .collect()
}

#[test]
fn shots_are_listed_visited_and_share_grades() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-shots-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Shots");
    for name in ["a.mp4", "b.mp4", "c.mp4"] {
        insert_media_into_project(
            &mut project,
            &folder.join(name),
            RationalTime::from_integer(4),
            false,
        )?;
    }
    let path = folder.join("shots.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);

    // Three shots, in order, at 2 s, 6 s and 10 s.
    let found = runtime.current_shots();
    assert_eq!(found.len(), 3);
    assert_eq!(
        found.iter().map(|shot| shot.middle).collect::<Vec<_>>(),
        [2, 6, 10].map(RationalTime::from_integer)
    );
    assert!(found.iter().all(|shot| !shot.graded));
    let [first, second, third] = [found[0].index, found[1].index, found[2].index];

    // The third shot has a blur, which is not part of a grade.
    let blur = VIDEO_EFFECTS
        .iter()
        .copied()
        .find(|kind| !is_grade(kind))
        .ok_or("no plain effect")?;
    {
        let (sequence_id, clip) = {
            let project = runtime.project.borrow();
            let project = project.as_ref().ok_or("project")?;
            (
                *project.active_sequence_key().ok_or("sequence")?,
                found[2].clip,
            )
        };
        runtime.commit_commands(
            &ui,
            vec![Command::SetClipEffects {
                sequence_id,
                track_id: clip.track_id,
                clip_id: clip.clip_id,
                effects: vec![VideoEffect::new(blur)],
            }],
            "Blur",
        )?;
    }

    // Clicking a card goes to its shot: selected, the playhead at its middle.
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Shots".into());
    window.draw("SHOTS")?;
    let cards = window.probe().shot_cards.clone();
    assert_eq!(
        cards.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        [first, second, third]
    );
    window.click(cards[0].1.center())?;
    assert_eq!(ui.get_selected_clip_index(), first);
    assert_eq!(runtime.playhead.get(), RationalTime::from_integer(2));

    // Grade the first shot, copy it, paste it onto the third.
    runtime.handle("colour.set.basic.0=0.5", &ui)?;
    assert!(runtime.current_shots()[0].graded);
    runtime.handle(&format!("shots.copy_grade.{first}"), &ui)?;
    let depth = runtime.undo.borrow().len();
    runtime.handle(&format!("shots.paste_grade.{third}"), &ui)?;
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    let names = grade_names(&runtime, third);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&blur.name()), "the blur stays: {names:?}");
    assert!(runtime.current_shots()[2].graded);
    assert_eq!(ui.get_feedback().as_str(), "Pasted the grade onto 1 shot");
    window.draw("SHOTS_GRADED")?;

    // Pasting onto a selected shot pastes onto every selected shot.
    runtime.select_clip(&ui, second);
    let ids: Vec<String> = [found[1].clip.clip_id, found[2].clip.clip_id]
        .iter()
        .map(|id| id.as_uuid().to_string())
        .collect();
    ui.set_selected_clips(ids.join(",").into());
    runtime.handle(&format!("shots.paste_grade.{second}"), &ui)?;
    assert_eq!(ui.get_feedback().as_str(), "Pasted the grade onto 2 shots");
    assert!(runtime.current_shots().iter().all(|shot| shot.graded));

    // One undo takes back one paste.
    ui.invoke_command_invoked("edit.undo".into());
    assert!(!runtime.current_shots()[1].graded);
    assert!(runtime.current_shots()[2].graded);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// Real media: each shot's card picture and full frame are rendered in the
/// background.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn shots_render_their_graded_frames() -> TestResult {
    set_active(None);
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Shot pictures");
    // The fixture lasts one second.
    crate::native_ui::insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    let runtime = NativeExportRuntime::new(Some(project), None);
    let found = runtime.current_shots();
    assert_eq!(found.len(), 1);
    let started = std::time::Instant::now();
    while runtime.poll_shot_pictures(&found) {
        assert!(started.elapsed().as_secs() < 60, "the render took too long");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let pictures = runtime.shot_pictures.borrow();
    assert_eq!(pictures.failure(&found[0].key), None);
    let card = pictures.picture(&found[0].key).ok_or("no picture")?;
    assert!(card.size().width <= 320 && card.size().width > 0);
    drop(pictures);
    let frame = runtime.shot_frame(&found[0].key).ok_or("no frame")?;
    assert!(frame.size().width >= card.size().width);
    runtime.refresh_shot_pictures();
    assert!(
        runtime
            .shot_pictures
            .borrow()
            .picture(&found[0].key)
            .is_none()
    );
    Ok(())
}

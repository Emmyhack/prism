//! Colour mode: the Clip Grid selects clips and shows their grades, the
//! monitor's comparison and scope HUD toggles work.

use super::offscreen::{Offscreen, snapshot};
use super::tests::{TestResult, click, settle, studio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::toolkit::{self, Model};
use prism_commands::CommandEngine;
use prism_timeline::RationalTime;

/// Two video clips (0-3 s and 3-6 s, with their audio); the first graded.
fn graded_project() -> TestResult<prism_project::Project> {
    let mut project = prism_project::Project::new("Grading");
    let seconds = RationalTime::from_integer(3);
    crate::native_ui::insert_stream_media_into_project(
        &mut project,
        std::path::Path::new("interview.mp4"),
        seconds,
        true,
        true,
        None,
    )?;
    let media_id = *project.media.keys().next().ok_or("missing media")?;
    let append =
        crate::native_ui::append_source_commands(&project, media_id, RationalTime::ZERO, seconds)?;
    CommandEngine::execute_transaction(&mut project, "Append", append)?;
    let first = project
        .active_sequence()
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .find(|track| track.kind == prism_project::TrackKind::Video)
        .and_then(|track| track.clips.first())
        .map(|clip| clip.id)
        .ok_or("no video clip")?;
    project.set_clip_effects(
        first,
        vec![
            prism_project::VideoEffect::new(prism_project::VIDEO_EFFECTS[0]),
            prism_project::VideoEffect::new(prism_project::VideoEffectKind::GaussianBlur {
                radius: 2.0,
            }),
        ],
    );
    Ok(project)
}

/// A 32 × 18 frame, mid grey.
fn grey() -> toolkit::Image {
    toolkit::rgba_image(&[0x80; 32 * 18 * 4], 32, 18)
}

#[test]
fn colour_mode_grades_from_the_clip_grid() -> TestResult {
    let studio = studio()?;
    let project = graded_project()?;
    crate::native_ui::apply_project_summary(
        &studio.ui,
        &project,
        std::path::Path::new("grading.prism"),
    );
    *studio.runtime.project.borrow_mut() = Some(project);
    let selected = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&selected);
    studio
        .ui
        .on_clip_selected(move |index| sink.borrow_mut().push(index));
    let seeks = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&seeks);
    studio
        .ui
        .on_seek(move |ratio| sink.borrow_mut().push(ratio));
    studio.ui.set_active_workspace("COLOUR".into());
    studio.ui.set_sequence_width(32);
    studio.ui.set_sequence_height(18);
    studio.ui.set_program_frame(grey());
    studio.ui.set_has_program_frame(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "COLOUR_MODE");

    let grid = super::colour_mode::colour_layout(egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::vec2(
            1440.0,
            900.0 - super::MENU_BAR - super::header::HEIGHT - studio.status_height(),
        ),
    ));
    // The second card: the clip from 3 s.
    let top = super::header::HEIGHT + grid.grid.top() + 40.0;
    click(
        &mut screen,
        &studio,
        grid.grid.left() + 12.0 + 126.0 + 40.0,
        top + 30.0,
    )?;
    let clips = studio.ui.get_timeline_clips();
    let index = *selected.borrow().last().ok_or("no clip selected")?;
    let clip = clips.row_data(usize::try_from(index)?).ok_or("no clip")?;
    assert!(
        !clip.audio && clip.start_ratio > 0.4,
        "the later video clip"
    );
    let seek = *seeks.borrow().last().ok_or("no seek")?;
    assert!((seek - 0.75).abs() < 0.01, "to its middle: {seek}");

    // Split comparison holds the frame, then the HUD toggles.
    let monitor = grid.monitor;
    let toolbar = super::header::HEIGHT + monitor.top() + 30.0 + 15.0;
    click(
        &mut screen,
        &studio,
        monitor.left() + 4.0 + 56.0 + 2.0 + 90.0 + 2.0 + 20.0,
        toolbar,
    )?;
    let comparing = |key: &str| {
        screen
            .ctx
            .data(|data| data.get_temp::<bool>(egui::Id::new(key)))
            .unwrap_or(false)
    };
    assert!(
        comparing("program-comparison") && comparing("program-comparison-split"),
        "Split holds the Program frame and compares"
    );
    let huds = studio.ui.get_colour_huds();
    let parade =
        monitor.left() + 4.0 + 56.0 + 90.0 + 46.0 + 84.0 + 4.0 * 2.0 + 12.0 + 82.0 + 2.0 + 30.0;
    click(&mut screen, &studio, parade, toolbar)?;
    assert_eq!(studio.ui.get_colour_huds(), huds ^ 2, "Parade toggled");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "COLOUR_MODE_SPLIT");
    Ok(())
}

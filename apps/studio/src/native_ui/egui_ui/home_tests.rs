//! Home in an offscreen window: the start tiles, the open project and
//! recovery, and the recent projects with their filter.

use super::offscreen::{Offscreen, snapshot};
use super::tests::{TestResult, click, pixel, recorded_commands, settle, studio};
use super::theme;
use crate::native_ui::RecentProjectItem;
use crate::native_ui::toolkit;
use std::cell::RefCell;
use std::rc::Rc;

/// Home with an open project and recovery: Continue editing, Recover as….
const HOME_CONTINUE: (f32, f32) = (1098.0, 318.0);
const HOME_RECOVER: (f32, f32) = (1116.0, 418.0);

#[test]
fn home_draws_prism_alone_and_its_controls_respond_to_clicks() -> TestResult {
    let studio = studio()?;
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&opened);
    studio
        .ui
        .on_open_recent(move |index| sink.borrow_mut().push(index));
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_recent_projects(toolkit::list(vec![
        RecentProjectItem {
            name: "Interview".into(),
            path: "/footage/Interview.prism".into(),
            missing: false,
            modified: "2 hours ago".into(),
        },
        RecentProjectItem {
            name: "Gone".into(),
            path: "/footage/Gone.prism".into(),
            missing: true,
            modified: "2 hours ago".into(),
        },
    ]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "HOME");
    assert_eq!(image.size, [2880, 1800]);

    // The graphite header and page, and the violet New project badge.
    assert_eq!(pixel(&image, 700.0, 2.0), theme::HEADER);
    assert_eq!(pixel(&image, 100.0, 400.0), theme::PANEL);
    assert_eq!(pixel(&image, 262.0, 181.0), theme::ACCENT);

    // The start tiles, the Edit tab, and a recent project open on click; a
    // missing one does not.
    click(&mut screen, &studio, 396.0, 193.0)?;
    click(&mut screen, &studio, 720.0, 193.0)?;
    click(&mut screen, &studio, 1044.0, 193.0)?;
    assert_eq!(
        commands.borrow().as_slice(),
        ["project.new", "project.open", "project.import_media"]
    );
    click(&mut screen, &studio, 600.0, 345.0)?;
    assert_eq!(opened.borrow().as_slice(), [0]);
    click(&mut screen, &studio, 600.0, 399.0)?;
    assert_eq!(opened.borrow().as_slice(), [0], "missing files do not open");
    click(&mut screen, &studio, 174.0, 20.0)?;
    assert_eq!(studio.ui.get_active_workspace().as_str(), "EDIT");
    Ok(())
}

#[test]
fn home_shows_the_open_project_its_recovery_and_continues_editing() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_has_project(true);
    studio.ui.set_project_name("Interview".into());
    studio
        .ui
        .set_project_path("/footage/Interview.prism".into());
    studio
        .ui
        .set_project_summary("1 media · 1 sequence · 2 tracks · 4 clips · revision 113".into());
    studio.ui.set_recovery_count(1);
    studio.ui.set_recovery_revision("113".into());
    studio
        .ui
        .set_recovery_path("/footage/Interview.prism.autosave.113".into());
    studio.ui.set_recent_projects(toolkit::list(vec![
        RecentProjectItem {
            name: "Interview".into(),
            path: "/footage/Interview.prism".into(),
            missing: false,
            modified: "Just now".into(),
        },
        RecentProjectItem {
            name: "Montage".into(),
            path: "/footage/Montage.prism".into(),
            missing: false,
            modified: "Yesterday".into(),
        },
        RecentProjectItem {
            name: "Gone".into(),
            path: "/footage/Gone.prism".into(),
            missing: true,
            modified: String::new().into(),
        },
    ]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "HOME-PROJECT");
    // Continue editing goes to Edit; Recover as… asks for the autosave.
    click(&mut screen, &studio, HOME_CONTINUE.0, HOME_CONTINUE.1)?;
    assert_eq!(studio.ui.get_active_workspace().as_str(), "EDIT");
    studio.ui.set_active_workspace("HOME".into());
    settle(&mut screen, &studio, 2)?;
    click(&mut screen, &studio, HOME_RECOVER.0, HOME_RECOVER.1)?;
    assert_eq!(commands.borrow().as_slice(), ["recovery.recover_latest"]);
    Ok(())
}

#[test]
fn the_recent_filter_hides_projects_that_do_not_match() -> TestResult {
    let studio = studio()?;
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&opened);
    studio
        .ui
        .on_open_recent(move |index| sink.borrow_mut().push(index));
    studio.ui.set_recent_projects(toolkit::list(vec![
        RecentProjectItem {
            name: "Interview".into(),
            path: "/a/Interview.prism".into(),
            missing: false,
            modified: "2 hours ago".into(),
        },
        RecentProjectItem {
            name: "Montage".into(),
            path: "/a/Montage.prism".into(),
            missing: false,
            modified: "2 hours ago".into(),
        },
    ]));
    studio.ui.set_home_filter("mont".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    // Only Montage is listed, so it fills the first row.
    click(&mut screen, &studio, 600.0, 345.0)?;
    assert_eq!(opened.borrow().as_slice(), [1]);
    Ok(())
}

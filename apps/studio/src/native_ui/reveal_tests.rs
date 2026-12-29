//! Reveal in Project and Reveal in Finder (`docs/QUESTIONS.md`, "Reveal in
//! Project and Finder (#686)").

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::reveal_ui::REVEALED;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, append_source_commands, apply_project_summary,
    bind_editor_callbacks,
};
use prism_commands::{Command, CommandEngine};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The timeline index of the first clip of `media`'s file name.
fn clip_of(runtime: &NativeExportRuntime, name: &str) -> TestResult<i32> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("project")?;
    let sequence = project.active_sequence().ok_or("sequence")?;
    let index = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .position(|clip| project.media[&clip.media_id].source_path.ends_with(name))
        .ok_or("clip")?;
    Ok(i32::try_from(index)?)
}

fn revealed() -> Vec<PathBuf> {
    REVEALED.with(|revealed| revealed.borrow_mut().drain(..).collect())
}

#[test]
fn reveal_selects_the_source_and_shows_its_file() -> TestResult {
    set_active(None);
    revealed();
    let folder = std::env::temp_dir().join(format!("prism-reveal-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    // Two sources, both on the timeline; the second sits in a bin.
    let mut project = Project::new("Reveal");
    let two = RationalTime::from_integer(2);
    let (interview, broll) = (folder.join("interview.mp4"), folder.join("street.mp4"));
    std::fs::write(&interview, b"")?;
    std::fs::write(&broll, b"")?;
    insert_media_into_project(&mut project, &interview, two, false)?;
    insert_media_into_project(&mut project, &broll, two, false)?;
    let ids: Vec<_> = project.media.keys().copied().collect();
    let street = *ids
        .iter()
        .find(|id| project.media[*id].source_path.ends_with("street.mp4"))
        .ok_or("street")?;
    let mut commands = vec![
        Command::CreateMediaBin {
            path: "B-roll".to_owned(),
        },
        Command::SetMediaBin {
            id: street,
            path: Some("B-roll".to_owned()),
        },
    ];
    for id in &ids {
        commands.extend(append_source_commands(
            &project,
            *id,
            RationalTime::ZERO,
            two,
        )?);
        CommandEngine::execute_transaction(&mut project, "Append", commands)?;
        commands = Vec::new();
    }
    let path = folder.join("reveal.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Markers".into());
    // A search that hides the street shot.
    ui.set_search("interview".into());
    runtime.filter_cards(&ui);

    // Reveal in Project: the bin opens, the search clears, it is selected.
    let index = clip_of(&runtime, "street.mp4")?;
    ui.invoke_clip_selected(index);
    ui.invoke_command_invoked("clip.reveal_project".into());
    assert_eq!(
        ui.get_feedback().as_str(),
        "Revealed street.mp4 in the Project panel"
    );
    let street_index = i32::try_from(ids.iter().position(|id| *id == street).ok_or("index")?)?;
    assert_eq!(ui.get_selected_media_index(), street_index);
    assert_eq!(ui.get_selected_media().as_str(), "street.mp4");
    assert_eq!(runtime.active_media_bin.borrow().as_deref(), Some("B-roll"));
    assert_eq!(ui.get_search().as_str(), "");
    assert_eq!(ui.get_browser_tab().as_str(), "Media");
    assert_eq!(runtime.reveal_media.get(), Some(street_index));

    // Reveal in Finder, from the clip and from the Project item.
    ui.invoke_command_invoked("clip.reveal_file".into());
    ui.invoke_command_invoked("media.reveal_file".into());
    assert_eq!(revealed(), [broll.clone(), broll.clone()]);

    // An offline file is not revealed.
    std::fs::remove_file(&interview)?;
    ui.invoke_clip_selected(clip_of(&runtime, "interview.mp4")?);
    ui.invoke_command_invoked("clip.reveal_file".into());
    assert_eq!(
        ui.get_feedback().as_str(),
        "The media file is offline: relink it first"
    );
    assert!(revealed().is_empty());
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

//! Reveal in Project and Reveal in Finder (`docs/QUESTIONS.md`, "Reveal in
//! Project and Finder (#686)"): from a timeline clip, select its source in
//! the Project panel; from a clip or a Project item, show its media file in
//! the system's file manager.

use super::selection;
use super::{NativeExportRuntime, PrismStudio};
use crate::i18n::en;
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::toolkit::Model as _;
use prism_core::MediaAssetId;
use prism_project::Project;
use std::path::{Path, PathBuf};

/// The menu label for showing a file, as each system names its file
/// manager.
pub(super) const fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        en("Reveal in Finder")
    } else if cfg!(windows) {
        en("Reveal in Explorer")
    } else {
        en("Show in File Manager")
    }
}

#[cfg(test)]
thread_local! {
    /// What tests revealed, in place of opening a window.
    pub(super) static REVEALED: std::cell::RefCell<Vec<PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Opens the file manager at `file`, selected where the system can.
#[cfg_attr(test, allow(clippy::unnecessary_wraps))]
fn reveal_file(file: &Path) -> Result<(), String> {
    #[cfg(test)]
    {
        REVEALED.with(|revealed| revealed.borrow_mut().push(file.to_path_buf()));
        Ok(())
    }
    #[cfg(not(test))]
    {
        let mut command = if cfg!(target_os = "macos") {
            let mut command = std::process::Command::new("open");
            command.arg("-R").arg(file);
            command
        } else if cfg!(windows) {
            let mut command = std::process::Command::new("explorer");
            command.arg(format!("/select,{}", file.display()));
            command
        } else {
            let mut command = std::process::Command::new("xdg-open");
            command.arg(file.parent().unwrap_or(file));
            command
        };
        command
            .spawn()
            .map(drop)
            .map_err(|error| format!("Could not open the file manager: {error}"))
    }
}

/// The media file behind `media`, when there is one on disk.
fn media_file(project: &Project, media: MediaAssetId) -> Result<PathBuf, String> {
    let asset = project
        .media
        .get(&media)
        .ok_or("That media is no longer in the project")?;
    if asset.is_nested_sequence() || asset.is_adjustment_layer() {
        return Err("This item is made in Prism and has no file".to_owned());
    }
    let path = PathBuf::from(&asset.source_path);
    if !path.is_file() {
        return Err("The media file is offline: relink it first".to_owned());
    }
    Ok(path)
}

/// The source of the selected timeline clip.
fn clip_media(project: &Project, ui: &PrismStudio) -> Result<MediaAssetId, String> {
    let clip = selection::clip_at(project, ui.get_selected_clip_index())
        .ok_or("Select a clip in the timeline first")?;
    project
        .active_sequence()
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .find(|candidate| candidate.id == clip.clip_id)
        .map(|candidate| candidate.media_id)
        .ok_or_else(|| "That clip is no longer in the sequence".to_owned())
}

impl NativeExportRuntime {
    pub(super) fn reveal_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        match command {
            "clip.reveal_project" => self.reveal_in_project(ui),
            "clip.reveal_file" => {
                let file = {
                    let project = self.project.borrow();
                    let project = project.as_ref().ok_or("Open a project first")?;
                    media_file(project, clip_media(project, ui)?)?
                };
                reveal_file(&file)
            }
            "media.reveal_file" => {
                let file = {
                    let project = self.project.borrow();
                    let project = project.as_ref().ok_or("Open a project first")?;
                    let media = project
                        .media
                        .keys()
                        .nth(
                            usize::try_from(ui.get_selected_media_index())
                                .map_err(|_| "Select an item in the Project panel first")?,
                        )
                        .copied()
                        .ok_or("That media is no longer in the project")?;
                    media_file(project, media)?
                };
                reveal_file(&file)
            }
            _ => Err(format!("Unknown command {command}")),
        }
    }

    /// Brings the Project panel forward with the clip's source selected:
    /// its bin open, and the search and filter cleared when they hide it.
    fn reveal_in_project(&self, ui: &PrismStudio) -> Result<(), String> {
        let (index, name, bin) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let media = clip_media(project, ui)?;
            let index = project
                .media
                .keys()
                .position(|id| *id == media)
                .and_then(|index| i32::try_from(index).ok())
                .ok_or("That clip's media is no longer in the project")?;
            let asset = &project.media[&media];
            let name = Path::new(&asset.source_path).file_name().map_or_else(
                || asset.source_path.clone(),
                |name| name.to_string_lossy().into_owned(),
            );
            (index, name, project.media_bin(media).map(str::to_owned))
        };
        self.show_bin(ui, bin);
        let shown = |ui: &PrismStudio| ui.get_media_cards().iter().any(|card| card.index == index);
        if !shown(ui) {
            ui.set_search("".into());
            ui.set_media_filter(0);
            self.filter_cards(ui);
        }
        ui.set_selected_media_index(index);
        ui.set_selected_media(name.as_str().into());
        ui.invoke_media_selected(index);
        self.reveal_media.set(Some(index));
        super::panel_focus::panel_command("panel.focus_project", ui)?;
        ui.set_feedback(format!("Revealed {name} in the Project panel").into());
        Ok(())
    }
}

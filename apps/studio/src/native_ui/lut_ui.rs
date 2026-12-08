//! LUTs in the Colour panel (`docs/QUESTIONS.md`, "LUTs"): choose a
//! `.cube` or `.3dl` file for the selected video clip, relink a moved one, or
//! remove it. The file is referenced where it is; the clip's LUT effect and
//! the project's entry for the file change together in one undoable step.

use super::effects_ui::{first_sequence, is_video, set};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::{ClipRef, Command};
use prism_core::{LutId, SequenceId};
use prism_project::{Project, VideoEffect, VideoEffectKind};
use std::collections::BTreeMap;
use std::path::Path;

/// Largest LUT file accepted (a 65-point cube is about 7 MB).
const MAX_LUT_BYTES: u64 = 64 * 1024 * 1024;

/// A LUT effect's name in Effect Controls: its file, or that it is missing.
pub(super) fn lut_title(path: Option<&String>) -> String {
    match path {
        Some(path) if Path::new(path).is_file() => format!("LUT · {}", file_name(path)),
        Some(path) => format!("LUT · {} (missing)", file_name(path)),
        None => "LUT".to_owned(),
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The first LUT effect's position and LUT in `effects`.
fn first_lut(effects: &[VideoEffect]) -> Option<(usize, LutId)> {
    effects
        .iter()
        .enumerate()
        .find_map(|(index, effect)| match effect.kind {
            VideoEffectKind::Lut { lut, .. } => Some((index, lut)),
            _ => None,
        })
}

/// Shows the clip's LUT, if any, in the Colour panel.
pub(super) fn show_lut(ui: &PrismStudio, effects: &[VideoEffect], luts: &BTreeMap<LutId, String>) {
    let path = first_lut(effects).and_then(|(_, lut)| luts.get(&lut));
    ui.set_colour_lut(path.map(|path| file_name(path)).unwrap_or_default().into());
    ui.set_colour_lut_missing(path.is_some_and(|path| !Path::new(path).is_file()));
    // The first LUT effect's stack position and intensity, for the panel's
    // Intensity slider (-1 when the clip has no LUT).
    let (index, intensity) = effects
        .iter()
        .enumerate()
        .find_map(|(index, effect)| match effect.kind {
            VideoEffectKind::Lut { intensity, .. } => Some((index, intensity)),
            _ => None,
        })
        .map_or((-1, 1.0), |(index, intensity)| {
            (i32::try_from(index).unwrap_or(-1), intensity)
        });
    ui.set_colour_lut_index(index);
    ui.set_colour_lut_intensity(intensity);
}

/// Checks the file format, readability, and size before attaching a LUT.
pub(super) fn check_lut_file(path: &Path) -> Result<(), String> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "cube" | "3dl") {
        return Err("Choose a .cube or .3dl LUT file".to_owned());
    }
    let read_error = |error| format!("Cannot read {}: {error}", path.display());
    let file = std::fs::File::open(path).map_err(read_error)?;
    let metadata = file.metadata().map_err(read_error)?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("Choose a non-empty LUT file".to_owned());
    }
    if metadata.len() > MAX_LUT_BYTES {
        return Err("That LUT file is too large".to_owned());
    }
    if extension == "cube" {
        prism_render::cube_lut_kind(path).map_err(read_error)?;
    }
    Ok(())
}

/// The selected video clip and the sequence it is in.
fn selected_video(project: &Project, ui: &PrismStudio) -> Result<(SequenceId, ClipRef), String> {
    let sequence_id = first_sequence(project)?;
    let clip = selection::clip_at(project, ui.get_selected_clip_index())
        .filter(|clip| is_video(project, sequence_id, *clip))
        .ok_or("Select a video clip first")?;
    Ok((sequence_id, clip))
}

impl NativeExportRuntime {
    /// `colour.lut.choose`, `colour.lut.relink` and `colour.lut.remove`.
    pub(super) fn lut_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let dialog = || {
            rfd::FileDialog::new()
                .set_title("Choose a LUT")
                .add_filter("LUT", &["cube", "3dl"])
                .pick_file()
        };
        match command {
            "colour.lut.choose" => match dialog() {
                Some(path) => self.use_lut(ui, &path),
                None => Ok(()),
            },
            "colour.lut.relink" => match dialog() {
                Some(path) => self.relink_lut(ui, &path),
                None => Ok(()),
            },
            "colour.lut.remove" => self.remove_lut(ui),
            _ => Err("Unknown LUT action".to_owned()),
        }
    }

    /// Gives the selected clip the LUT at `path`, replacing its LUT if it
    /// has one; the file dialog is separate so tests can call this.
    pub(super) fn use_lut(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        check_lut_file(path)?;
        let source = path.to_string_lossy().into_owned();
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, clip) = selected_video(project, ui)?;
            // A file the project already lists keeps its entry.
            let existing = project
                .luts()
                .iter()
                .find(|(_, listed)| **listed == source)
                .map(|(id, _)| *id);
            let lut = existing.unwrap_or_else(LutId::new);
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let effect = VideoEffect::new(VideoEffectKind::Lut {
                lut,
                intensity: 1.0,
            });
            match first_lut(&effects) {
                Some((index, _)) => effects[index].kind = effect.kind,
                None => effects.push(effect),
            }
            let mut commands = Vec::new();
            if existing.is_none() {
                commands.push(Command::AddLut {
                    id: lut,
                    source_path: source,
                });
            }
            commands.push(set(sequence_id, clip, effects));
            commands
        };
        self.commit_commands(ui, commands, "Apply LUT")?;
        self.update_inspector(ui);
        ui.set_feedback(format!("Applied the {} LUT", file_name(&path.to_string_lossy())).into());
        Ok(())
    }

    /// Points the selected clip's LUT at `path`; every clip using that LUT
    /// follows.
    pub(super) fn relink_lut(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        check_lut_file(path)?;
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (_, clip) = selected_video(project, ui)?;
            let (_, lut) = first_lut(project.clip_effects(clip.clip_id))
                .ok_or("The clip has no LUT to relink")?;
            Command::RelinkLut {
                id: lut,
                source_path: path.to_string_lossy().into_owned(),
            }
        };
        self.commit(ui, command, "Relink LUT")?;
        self.update_inspector(ui);
        ui.set_feedback("Relinked the LUT".into());
        Ok(())
    }

    fn remove_lut(&self, ui: &PrismStudio) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, clip) = selected_video(project, ui)?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let Some((index, _)) = first_lut(&effects) else {
                return Ok(());
            };
            effects.remove(index);
            set(sequence_id, clip, effects)
        };
        self.commit(ui, command, "Remove LUT")?;
        self.update_inspector(ui);
        ui.set_feedback("Removed the LUT".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{check_lut_file, lut_title};

    #[test]
    fn accepts_one_and_three_dimensional_cube_files_and_names_missing_files()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-lut-check-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let good = folder.join("look.cube");
        std::fs::write(
            &good,
            "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
        )?;
        check_lut_file(&good)?;
        let one_d = folder.join("curve.cube");
        std::fs::write(&one_d, "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n")?;
        check_lut_file(&one_d)?;
        let invalid = folder.join("invalid.cube");
        std::fs::write(&invalid, "TITLE \"No table\"\n")?;
        assert!(check_lut_file(&invalid).is_err());
        assert!(check_lut_file(&folder.join("photo.png")).is_err());
        assert!(check_lut_file(&folder.join("gone.cube")).is_err());
        assert_eq!(
            lut_title(Some(&good.to_string_lossy().into_owned())),
            "LUT · look.cube"
        );
        assert_eq!(
            lut_title(Some(&"/nowhere/film.cube".to_owned())),
            "LUT · film.cube (missing)"
        );
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}

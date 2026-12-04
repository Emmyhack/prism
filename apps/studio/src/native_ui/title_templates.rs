//! Portable templates for timed text overlays.

use super::{NativeExportRuntime, PrismStudio};
use prism_core::TitleId;
use prism_project::Title;
use prism_script::TitleDto;
use prism_timeline::RationalTime;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const MAX_BYTES: u64 = 256 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct TitleTemplate {
    format: String,
    version: u32,
    title: TitleDto,
}

pub(super) fn save(path: &Path, title: &Title) -> Result<(), String> {
    let mut title = TitleDto::from(title);
    title.start.value = 0;
    title.start.timescale = 1;
    let template = TitleTemplate {
        format: "prism-title".to_owned(),
        version: 1,
        title,
    };
    let bytes = serde_json::to_vec_pretty(&template).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("The title template is too large".to_owned());
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not create title template: {error}"))?;
    let result = output.write_all(&bytes).and_then(|()| output.sync_all());
    drop(output);
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(format!("Could not save title template: {error}"));
    }
    Ok(())
}

fn load(path: &Path, start: RationalTime) -> Result<Title, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read title template: {error}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("The title template is too large".to_owned());
    }
    let template: TitleTemplate = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not read title template: {error}"))?;
    if template.format != "prism-title" || template.version != 1 {
        return Err("Choose a supported Prism title template".to_owned());
    }
    let mut title = Title::try_from(template.title).map_err(|error| error.to_string())?;
    title.id = TitleId::new();
    title.start = start;
    if !title.is_valid() {
        return Err("The template contains an invalid title".to_owned());
    }
    Ok(title)
}

impl NativeExportRuntime {
    pub(super) fn save_title_template(&self, ui: &PrismStudio) -> Result<(), String> {
        let selection =
            usize::try_from(ui.get_selected_title_index()).map_err(|_| "Select a title first")?;
        let title = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .and_then(|sequence| sequence.titles.get(selection))
            .cloned()
            .ok_or("Selected title is unavailable")?;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Prism title template", &["json"])
            .set_file_name("title.prism-title.json")
            .save_file()
        {
            save(&path, &title)?;
            ui.set_feedback("Title template saved".into());
        }
        Ok(())
    }

    pub(super) fn open_title_template(&self, ui: &PrismStudio) -> Result<(), String> {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Prism title template", &["json"])
            .pick_file()
        {
            self.insert_title_template(ui, &path)?;
        }
        Ok(())
    }

    pub(super) fn insert_title_template(
        &self,
        ui: &PrismStudio,
        path: &Path,
    ) -> Result<(), String> {
        let sequence = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.keys().next().copied())
            .ok_or("No sequence available")?;
        let title = load(path, self.playhead.get())?;
        self.insert_graphic(ui, sequence, title, "Insert title template")
    }
}

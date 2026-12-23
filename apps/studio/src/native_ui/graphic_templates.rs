//! Portable templates for a single editable title, with its text style and
//! shapes. Templates saved before styles were kept have none and open
//! plain.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_core::TitleId;
use prism_project::{Title, TitleStyle};
use prism_script::{TitleDto, TitleStyleDto};
use prism_timeline::RationalTime;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::Path;

const MAX_TEMPLATE_BYTES: u64 = 256 * 1024;

#[derive(Serialize, Deserialize)]
struct TemplateFile {
    version: u32,
    title: TitleDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<TitleStyleDto>,
}

fn save(title: &Title, style: &TitleStyle, path: &Path) -> Result<(), String> {
    let mut title = TitleDto::from(title);
    title.start.value = 0;
    let style = (*style != TitleStyle::DEFAULT).then(|| TitleStyleDto::from(style));
    let bytes = serde_json::to_vec_pretty(&TemplateFile {
        version: 1,
        title,
        style,
    })
    .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_TEMPLATE_BYTES {
        return Err("The graphics template is too large".to_owned());
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not create graphics template: {error}"))?;
    let result = output.write_all(&bytes).and_then(|()| output.sync_all());
    drop(output);
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(format!("Could not save graphics template: {error}"));
    }
    Ok(())
}

fn load(path: &Path, start: RationalTime) -> Result<(Title, TitleStyle), String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_TEMPLATE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read graphics template: {error}"))?;
    if bytes.len() as u64 > MAX_TEMPLATE_BYTES {
        return Err("The graphics template is too large".to_owned());
    }
    let file: TemplateFile = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not read graphics template: {error}"))?;
    if file.version != 1 {
        return Err("This graphics template version is unsupported".to_owned());
    }
    let mut title = Title::try_from(file.title).map_err(|error| error.to_string())?;
    title.id = TitleId::new();
    title.start = start;
    let style = file
        .style
        .map(TitleStyle::try_from)
        .transpose()
        .map_err(|_| "The graphics template contains an invalid title".to_owned())?
        .unwrap_or_default();
    if !title.is_valid() || !style.is_valid() {
        return Err("The graphics template contains an invalid title".to_owned());
    }
    Ok((title, style))
}

impl NativeExportRuntime {
    pub(super) fn save_graphic_template(&self, ui: &PrismStudio) -> Result<(), String> {
        let (title, style) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let title = project
                    .active_sequence()?
                    .titles
                    .get(usize::try_from(ui.get_selected_title_index()).ok()?)?
                    .clone();
                let style = project.title_style(title.id);
                Some((title, style))
            })
            .ok_or("Select a title first")?;
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save Graphics Template")
            .set_file_name("Title.prism-title.json")
            .add_filter("Prism graphics template", &["json"])
            .save_file()
        {
            save(&title, &style, &path)?;
            ui.set_feedback("Saved graphics template".into());
        }
        Ok(())
    }

    pub(super) fn open_graphic_template(&self, ui: &PrismStudio) -> Result<(), String> {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open Graphics Template")
            .add_filter("Prism graphics template", &["json"])
            .pick_file()
        {
            let (title, style) = load(&path, self.playhead.get())?;
            let sequence = self
                .project
                .borrow()
                .as_ref()
                .and_then(|project| project.active_sequence_key().copied())
                .ok_or("Open a sequence first")?;
            self.insert_graphic(ui, sequence, title, style, "Add title from template")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_project::{RgbaColor, TitleAlignment, TitleFontWeight, TitleStroke};

    #[test]
    fn template_preserves_the_title_and_inserts_with_fresh_timing()
    -> Result<(), Box<dyn std::error::Error>> {
        let color = RgbaColor {
            red: 0.2,
            green: 0.4,
            blue: 0.8,
            alpha: 1.0,
        };
        let title = Title {
            id: TitleId::new(),
            text: "Name\nRole".to_owned(),
            font_family: "Inter".to_owned(),
            font_size: 32.0,
            font_weight: TitleFontWeight::Regular,
            alignment: TitleAlignment::Right,
            fill: color,
            stroke: Some(TitleStroke { color, width: 2.0 }),
            background: Some(color),
            start: RationalTime::from_integer(5),
            duration: RationalTime::new(3, 2)?,
        };
        let path = std::env::temp_dir().join(format!("prism-title-{}.json", title.id.as_uuid()));
        let style = TitleStyle {
            italic: true,
            shapes: vec![prism_project::TitleShape::BAR],
            ..TitleStyle::DEFAULT
        };
        save(&title, &style, &path)?;
        assert!(save(&title, &style, &path).is_err());
        let start = RationalTime::from_integer(17);
        let (loaded, loaded_style) = load(&path, start)?;
        fs::remove_file(&path)?;
        assert_eq!(loaded_style, style, "the style and shapes travel too");
        // A plain title's template has no style, like older templates.
        save(&title, &TitleStyle::DEFAULT, &path)?;
        let text = fs::read_to_string(&path)?;
        assert!(!text.contains("\"style\""));
        assert_eq!(load(&path, start)?.1, TitleStyle::DEFAULT);
        fs::remove_file(path)?;
        assert_ne!(loaded.id, title.id);
        assert_eq!(
            loaded,
            Title {
                id: loaded.id,
                start,
                ..title
            }
        );
        Ok(())
    }
}

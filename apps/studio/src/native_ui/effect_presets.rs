//! Portable video effect presets. The file retains effect order, bypass flags
//! and the LUT references needed to apply the stack in another project.

use super::effects_ui::{first_sequence, is_video};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_core::LutId;
use prism_project::{MAX_CLIP_EFFECTS, Project, VideoEffect, VideoEffectKind};
use prism_script::{LutDto, VideoEffectDto};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const MAX_PRESET_BYTES: u64 = 256 * 1024;

#[derive(Debug, Deserialize, Serialize)]
struct PresetFile {
    version: u32,
    effects: Vec<VideoEffectDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    luts: Vec<LutDto>,
}

struct EffectPreset {
    effects: Vec<VideoEffect>,
    luts: BTreeMap<LutId, String>,
}

fn referenced_luts(effects: &[VideoEffect]) -> BTreeSet<LutId> {
    effects
        .iter()
        .filter_map(|effect| match effect.kind {
            VideoEffectKind::Lut { lut } => Some(lut),
            _ => None,
        })
        .collect()
}

impl EffectPreset {
    fn from_clip(project: &Project, effects: &[VideoEffect]) -> Result<Self, String> {
        let luts = referenced_luts(effects)
            .into_iter()
            .map(|id| {
                project
                    .lut_path(id)
                    .map(|path| (id, path.to_owned()))
                    .ok_or("The clip is missing a LUT reference")
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            effects: effects.to_vec(),
            luts,
        })
    }

    fn load(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_PRESET_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|error| format!("Could not read preset: {error}"))?;
        if bytes.len() as u64 > MAX_PRESET_BYTES {
            return Err("The preset file is too large".to_owned());
        }
        let file: PresetFile = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Could not read preset: {error}"))?;
        if file.version != 1 {
            return Err("This preset file version is unsupported".to_owned());
        }
        let effects: Vec<VideoEffect> = file.effects.into_iter().map(Into::into).collect();
        if effects.is_empty()
            || effects.len() > MAX_CLIP_EFFECTS
            || effects.iter().any(|effect| !effect.kind.is_valid())
        {
            return Err("The preset contains an invalid effect stack".to_owned());
        }
        let luts = file
            .luts
            .into_iter()
            .map(|lut| (LutId::from_uuid(lut.id), lut.source_path))
            .collect::<BTreeMap<_, _>>();
        let used = referenced_luts(&effects);
        if luts.len() != used.len()
            || used.iter().any(|id| {
                luts.get(id)
                    .is_none_or(|path| path.trim().is_empty() || path.contains('\0'))
            })
        {
            return Err("The preset has invalid LUT references".to_owned());
        }
        Ok(Self { effects, luts })
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let file = PresetFile {
            version: 1,
            effects: self.effects.iter().copied().map(Into::into).collect(),
            luts: self
                .luts
                .iter()
                .map(|(id, path)| LutDto {
                    id: id.as_uuid(),
                    source_path: path.clone(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_PRESET_BYTES {
            return Err("The preset file is too large".to_owned());
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| format!("Could not create preset: {error}"))?;
        let result = output.write_all(&bytes).and_then(|()| output.sync_all());
        drop(output);
        if let Err(error) = result {
            let _ = fs::remove_file(path);
            return Err(format!("Could not save preset: {error}"));
        }
        Ok(())
    }
}

impl NativeExportRuntime {
    pub(super) fn save_effect_preset(&self, ui: &PrismStudio) -> Result<(), String> {
        let preset = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence, *clip))
                .ok_or("Select a video clip with effects")?;
            let effects = project.clip_effects(clip.clip_id);
            if effects.is_empty() {
                return Err("The selected clip has no effects to save".to_owned());
            }
            EffectPreset::from_clip(project, effects)?
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save Effect Preset")
            .set_file_name("Effects.prism-effects.json")
            .add_filter("Prism effect preset", &["json"])
            .save_file()
        {
            preset.save(&path)?;
            ui.set_feedback("Saved effect preset".into());
        }
        Ok(())
    }

    pub(super) fn open_effect_preset(&self, ui: &PrismStudio) -> Result<(), String> {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Apply Effect Preset")
            .add_filter("Prism effect preset", &["json"])
            .pick_file()
        {
            let preset = EffectPreset::load(&path)?;
            let name = path.file_name().map_or_else(
                || "effect preset".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            self.apply_video_stack(ui, &name, &preset.effects, &preset.luts, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_keeps_order_bypass_and_lut_files() -> Result<(), Box<dyn std::error::Error>> {
        let lut = LutId::new();
        let path = std::env::temp_dir().join(format!("prism-preset-{}.json", lut.as_uuid()));
        let preset = EffectPreset {
            effects: vec![
                VideoEffect {
                    enabled: false,
                    kind: VideoEffectKind::GaussianBlur { radius: 7.5 },
                },
                VideoEffect::new(VideoEffectKind::Lut { lut }),
            ],
            luts: BTreeMap::from([(lut, "/looks/film.cube".to_owned())]),
        };
        preset.save(&path)?;
        assert!(
            preset.save(&path).is_err(),
            "an existing preset is preserved"
        );
        let loaded = EffectPreset::load(&path)?;
        fs::remove_file(&path)?;
        assert_eq!(loaded.effects, preset.effects);
        assert_eq!(loaded.luts, preset.luts);
        Ok(())
    }
}

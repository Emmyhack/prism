//! Portable audio and video effect presets. The file retains effect order, bypass flags
//! and the LUT references needed to apply the stack in another project.

use super::effects_ui::first_sequence;
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_core::LutId;
use prism_project::{
    AudioEffect, AudioEffectKind, MAX_CLIP_AUDIO_EFFECTS, MAX_CLIP_EFFECTS, Project, VideoEffect,
    VideoEffectKind,
};
use prism_script::{AudioEffectDto, LutDto, VideoEffectDto};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const MAX_PRESET_BYTES: u64 = 256 * 1024;

enum PresetStack {
    Video(&'static [VideoEffectKind]),
    Audio(&'static [AudioEffectKind]),
}

pub(super) struct BuiltInPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    stack: PresetStack,
}

impl BuiltInPreset {
    pub(super) fn is_audio(&self) -> bool {
        matches!(self.stack, PresetStack::Audio(_))
    }
}

pub(super) const BUILT_IN_PRESETS: &[BuiltInPreset] = &[
    BuiltInPreset {
        id: "contrast_mono",
        name: "Contrast Monochrome",
        detail: "Video · Black & White, then a moderate contrast boost",
        stack: PresetStack::Video(&[
            VideoEffectKind::BlackAndWhite,
            VideoEffectKind::BasicColor {
                exposure: 0.0,
                contrast: 0.2,
                saturation: 0.0,
                temperature: 0.0,
                tint: 0.0,
            },
        ]),
    },
    BuiltInPreset {
        id: "dialogue_cleanup",
        name: "Dialogue Cleanup",
        detail: "Audio · 80 Hz high-pass filter followed by light compression",
        stack: PresetStack::Audio(&[
            AudioEffectKind::HighPass { cutoff_hz: 80.0 },
            AudioEffectKind::Compressor {
                threshold_db: -18.0,
                ratio: 2.0,
                makeup_db: 0.0,
            },
        ]),
    },
];

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PresetFile {
    version: u32,
    effects: Vec<VideoEffectDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    audio_effects: Vec<AudioEffectDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    luts: Vec<LutDto>,
}

struct EffectPreset {
    effects: Vec<VideoEffect>,
    audio_effects: Vec<AudioEffect>,
    luts: BTreeMap<LutId, String>,
}

/// Why a preset cannot hold a stack with a CLAP plugin: presets keep
/// effects, and a plugin's settings live in the project.
const PLUGIN_PRESETS: &str = "Presets cannot hold CLAP plugins yet";

fn is_plugin(effect: &AudioEffect) -> bool {
    matches!(effect.kind, prism_project::AudioEffectKind::Plugin { .. })
}

fn referenced_luts(effects: &[VideoEffect]) -> BTreeSet<LutId> {
    effects
        .iter()
        .filter_map(|effect| match effect.kind {
            VideoEffectKind::Lut { lut, .. } => Some(lut),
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
            audio_effects: Vec::new(),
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
        if !matches!(file.version, 1 | 2) || (file.version == 1 && !file.audio_effects.is_empty()) {
            return Err("This preset file version is unsupported".to_owned());
        }
        let effects: Vec<VideoEffect> = file.effects.into_iter().map(Into::into).collect();
        let audio_effects: Vec<AudioEffect> =
            file.audio_effects.into_iter().map(Into::into).collect();
        if effects.is_empty() == audio_effects.is_empty()
            || effects.len() > MAX_CLIP_EFFECTS
            || audio_effects.len() > MAX_CLIP_AUDIO_EFFECTS
            || effects.iter().any(|effect| !effect.kind.is_valid())
            || audio_effects.iter().any(|effect| !effect.kind.is_valid())
        {
            return Err("The preset contains an invalid effect stack".to_owned());
        }
        if audio_effects.iter().any(is_plugin) {
            return Err(PLUGIN_PRESETS.to_owned());
        }
        let listed_luts = file.luts.len();
        let luts = file
            .luts
            .into_iter()
            .map(|lut| (LutId::from_uuid(lut.id), lut.source_path))
            .collect::<BTreeMap<_, _>>();
        let used = referenced_luts(&effects);
        if luts.len() != listed_luts
            || luts.len() != used.len()
            || used.iter().any(|id| {
                luts.get(id)
                    .is_none_or(|path| path.trim().is_empty() || path.contains('\0'))
            })
        {
            return Err("The preset has invalid LUT references".to_owned());
        }
        Ok(Self {
            effects,
            audio_effects,
            luts,
        })
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let file = PresetFile {
            version: if self.audio_effects.is_empty() { 1 } else { 2 },
            effects: self.effects.iter().copied().map(Into::into).collect(),
            audio_effects: self.audio_effects.iter().copied().map(Into::into).collect(),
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
    pub(super) fn apply_builtin_effect_preset(
        &self,
        ui: &PrismStudio,
        id: &str,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let preset = BUILT_IN_PRESETS
            .iter()
            .find(|preset| preset.id == id)
            .ok_or("Unknown effect preset")?;
        match preset.stack {
            PresetStack::Video(stack) => {
                let effects: Vec<_> = stack.iter().copied().map(VideoEffect::new).collect();
                self.apply_video_stack(ui, preset.name, &effects, &BTreeMap::new(), drop_target)
            }
            PresetStack::Audio(stack) => {
                let effects: Vec<_> = stack.iter().copied().map(AudioEffect::new).collect();
                self.apply_audio_stack(ui, preset.name, &effects, drop_target)
            }
        }
    }

    pub(super) fn save_effect_preset(&self, ui: &PrismStudio) -> Result<(), String> {
        let preset = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .ok_or("Select a clip with effects")?;
            let effects = project.clip_effects(clip.clip_id);
            let audio_effects = project.clip_audio_effects(clip.clip_id);
            if super::effects_ui::is_video(project, sequence, clip) && !effects.is_empty() {
                EffectPreset::from_clip(project, effects)?
            } else if audio_effects.iter().any(is_plugin) {
                return Err(PLUGIN_PRESETS.to_owned());
            } else if !audio_effects.is_empty() {
                EffectPreset {
                    effects: Vec::new(),
                    audio_effects: audio_effects.to_vec(),
                    luts: BTreeMap::new(),
                }
            } else {
                return Err("The selected clip has no effects to save".to_owned());
            }
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save Effect Preset")
            .set_file_name("Effects.prism-effects.json")
            .add_filter("Prism effect preset", &["json"])
            .save_file()
        {
            preset.save(&path)?;
            self.remember_preset(ui, &path, !preset.audio_effects.is_empty());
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
            self.apply_preset_file(ui, &path, None)?;
        }
        Ok(())
    }

    /// Applies the preset file at `path` to the selected clips of its kind,
    /// or the clip it was dropped on, then lists it first among your presets.
    fn apply_preset_file(
        &self,
        ui: &PrismStudio,
        path: &Path,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let preset = EffectPreset::load(path)?;
        let name = path.file_name().map_or_else(
            || "effect preset".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let audio = !preset.audio_effects.is_empty();
        if audio {
            self.apply_audio_stack(ui, &name, &preset.audio_effects, drop_target)?;
        } else {
            self.apply_video_stack(ui, &name, &preset.effects, &preset.luts, drop_target)?;
        }
        self.remember_preset(ui, path, audio);
        Ok(())
    }

    /// Shows the remembered presets in the Effects browser.
    pub(super) fn refresh_own_presets(&self, ui: &PrismStudio) {
        if let Some(store) = self.preset_store.borrow().as_deref() {
            ui.set_own_presets(crate::saved_presets::load(store).unwrap_or_default());
        }
    }

    /// Lists `path` first among your presets, and keeps the list.
    fn remember_preset(&self, ui: &PrismStudio, path: &Path, audio: bool) {
        let list = crate::saved_presets::remembered(
            ui.own_presets(),
            crate::saved_presets::SavedPreset::new(path, audio),
        );
        self.keep_own_presets(ui, list);
    }

    fn keep_own_presets(&self, ui: &PrismStudio, list: Vec<crate::saved_presets::SavedPreset>) {
        if let Some(store) = self.preset_store.borrow().as_deref() {
            // The list is a convenience: failing to keep it loses nothing.
            let _ = crate::saved_presets::save(store, &list);
        }
        ui.set_own_presets(list);
    }

    /// `effect.preset.own.<n>`: applies your preset `index` (to the clip it
    /// was dropped on, if any). A file that has gone is taken off the list.
    pub(super) fn apply_own_preset(
        &self,
        ui: &PrismStudio,
        index: usize,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let list = ui.own_presets();
        let preset = list.get(index).ok_or("Unknown preset")?;
        let path = std::path::PathBuf::from(&preset.path);
        if !path.is_file() {
            let name = preset.name.clone();
            self.forget_own_preset(ui, index)?;
            return Err(format!(
                "The preset file for {name} is no longer there; it was taken off the list"
            ));
        }
        self.apply_preset_file(ui, &path, drop_target)
    }

    /// `effect.preset.forget.<n>`: takes your preset `index` off the list;
    /// the file stays.
    pub(super) fn forget_own_preset(&self, ui: &PrismStudio, index: usize) -> Result<(), String> {
        let mut list = ui.own_presets();
        if index >= list.len() {
            return Err("Unknown preset".to_owned());
        }
        list.remove(index);
        self.keep_own_presets(ui, list);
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
                    limits_next: false,
                },
                VideoEffect::new(VideoEffectKind::Lut {
                    lut,
                    intensity: 1.0,
                }),
            ],
            audio_effects: Vec::new(),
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

    #[test]
    fn audio_preset_preserves_order_and_bypass() -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::AudioEffectKind;
        let path = std::env::temp_dir().join(format!(
            "prism-audio-preset-{}.json",
            LutId::new().as_uuid()
        ));
        let preset = EffectPreset {
            effects: Vec::new(),
            audio_effects: vec![
                AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 120.0 }),
                AudioEffect {
                    enabled: false,
                    kind: AudioEffectKind::Compressor {
                        threshold_db: -24.0,
                        ratio: 4.0,
                        makeup_db: 1.0,
                    },
                },
            ],
            luts: BTreeMap::new(),
        };
        preset.save(&path)?;
        let loaded = EffectPreset::load(&path)?;
        fs::remove_file(path)?;
        assert_eq!(loaded.audio_effects, preset.audio_effects);
        assert!(loaded.effects.is_empty());
        Ok(())
    }
}

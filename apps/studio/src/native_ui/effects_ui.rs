//! Video effects in Studio (`docs/QUESTIONS.md`, "Video effects"): the
//! Effects browser and the selected clip's stack in Effect Controls. Every
//! change replaces the clip's stack through `SetClipEffects`, so each is one
//! undoable step.

use super::{
    EffectCatalogItem, EffectItem, EffectParam, NativeExportRuntime, PrismStudio, selection,
};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::SequenceId;
use prism_project::{
    CURVE_NAMES, Project, TrackKind, VIDEO_EFFECTS, VideoEffect, VideoEffectKind, WHEEL_NAMES,
};

/// What each effect does, for the browser.
fn detail(kind: &VideoEffectKind) -> &'static str {
    match kind {
        VideoEffectKind::BasicColor { .. } => "Exposure, contrast, saturation, temperature, tint",
        VideoEffectKind::GaussianBlur { .. } => "Softens the picture",
        VideoEffectKind::Sharpen { .. } => "Crisps edges and detail",
        VideoEffectKind::BlackAndWhite => "Removes all colour",
        VideoEffectKind::Vignette { .. } => "Darkens the corners like a lens",
        VideoEffectKind::ShapedVignette { .. } => {
            "Darkens the edges: amount, midpoint, roundness, feather"
        }
        VideoEffectKind::Tone { .. } => "Highlights, shadows, whites and blacks",
        VideoEffectKind::HueSaturation { .. } => "Hue, saturation and luminance by colour",
        VideoEffectKind::HslSecondary { .. } => "Corrects only colours near a key colour",
        VideoEffectKind::ColourMatch { .. } => "Matches a clip's colour to a reference frame",
        VideoEffectKind::AntiFlicker { .. } => "Softens thin horizontal lines that shimmer",
        VideoEffectKind::Mask { .. } => {
            "Shows the clip only inside a shape, or outside it; the tracks beneath show elsewhere"
        }
        VideoEffectKind::PathMask { .. } => {
            "Shows the clip only inside a shape drawn with bezier points, or outside it"
        }
        VideoEffectKind::ColorWheels { .. } => {
            "Colour balance for shadows, midtones and highlights"
        }
        VideoEffectKind::Curves { .. } => "Master and red, green, blue tone curves",
        VideoEffectKind::Lut { .. } => "A look from a .cube or .3dl file",
        VideoEffectKind::Invert { .. } => "Inverts the colours, like a negative",
        VideoEffectKind::Posterize { .. } => "Reduces each colour to a few flat levels",
        VideoEffectKind::Mosaic { .. } => "Large blocks of colour, to hide faces or plates",
        VideoEffectKind::DirectionalBlur { .. } => "Blurs along one direction, like fast motion",
        VideoEffectKind::Tint { .. } => "Maps dark and light tones to two colours",
        VideoEffectKind::Flip { .. } => "Mirrors the picture left to right or top to bottom",
        VideoEffectKind::Crop { .. } => "Hides the edges; the tracks beneath show there",
        VideoEffectKind::FindEdges => "Draws the picture's edges as lines",
        VideoEffectKind::Emboss => "Grey relief, as if pressed into metal",
        VideoEffectKind::LensDistortion { .. } => "Bends the picture like a wide or long lens",
        VideoEffectKind::Gamma { .. } => "Brightens or darkens the midtones",
        VideoEffectKind::CornerPin { .. } => "Moves the four corners onto a screen or sign",
        VideoEffectKind::Vibrance { .. } => "Saturates muted colours more than vivid ones",
        VideoEffectKind::ChromaticAberration { .. } => "Splits red and blue apart at the edges",
        VideoEffectKind::RefineEdge { .. } => {
            "Chokes, softens or hardens the edge of the masks and keys above it"
        }
        VideoEffectKind::LumaMask { .. } => {
            "Shows the clip only where its brightness is in a range"
        }
        VideoEffectKind::ColourMask { .. } => "Shows the clip only where its colour is near a key",
        VideoEffectKind::ChromaKey { .. } => {
            "Makes a green or blue screen transparent and removes its colour spill"
        }
        VideoEffectKind::Stabilise { .. } => {
            "Steadies shaky footage; the source is analysed once, in the background"
        }
    }
}

/// The family an effect belongs to, as editors group them; searchable.
pub(super) const fn group(kind: &VideoEffectKind) -> &'static str {
    match kind {
        VideoEffectKind::GaussianBlur { .. }
        | VideoEffectKind::Sharpen { .. }
        | VideoEffectKind::DirectionalBlur { .. }
        | VideoEffectKind::AntiFlicker { .. } => "Blur & Sharpen",
        VideoEffectKind::LensDistortion { .. }
        | VideoEffectKind::CornerPin { .. }
        | VideoEffectKind::Flip { .. }
        | VideoEffectKind::Crop { .. } => "Distort & Transform",
        VideoEffectKind::Invert { .. }
        | VideoEffectKind::Posterize { .. }
        | VideoEffectKind::Mosaic { .. }
        | VideoEffectKind::FindEdges
        | VideoEffectKind::Emboss
        | VideoEffectKind::ChromaticAberration { .. }
        | VideoEffectKind::Vignette { .. }
        | VideoEffectKind::ShapedVignette { .. } => "Stylize",
        VideoEffectKind::Mask { .. }
        | VideoEffectKind::PathMask { .. }
        | VideoEffectKind::RefineEdge { .. }
        | VideoEffectKind::LumaMask { .. }
        | VideoEffectKind::ColourMask { .. }
        | VideoEffectKind::ChromaKey { .. } => "Masks",
        VideoEffectKind::Stabilise { .. } => "Repair",
        _ => "Colour",
    }
}

/// Whether every search term appears in the category, name, or description.
pub(super) fn effect_search_matches(query: &str, category: &str, name: &str, detail: &str) -> bool {
    let mut terms = query.split_whitespace().peekable();
    if terms.peek().is_none() {
        return true;
    }
    // English and the interface language both match.
    let mut searchable = format!("{category} {name} {detail}");
    if crate::i18n::language() != crate::i18n::Language::English {
        for text in [category, name, detail] {
            searchable.push(' ');
            searchable.push_str(&crate::i18n::tr(text));
        }
    }
    let searchable = searchable.to_lowercase();
    terms.all(|term| searchable.contains(&term.to_lowercase()))
}

/// Effects matching the browser search.
pub(super) fn catalog_items(query: &str) -> Vec<EffectCatalogItem> {
    let mut items: Vec<EffectCatalogItem> = VIDEO_EFFECTS
        .iter()
        .enumerate()
        .filter(|(_, kind)| {
            let category = format!("Video Effects {}", group(kind));
            effect_search_matches(query, &category, kind.name(), detail(kind))
        })
        .map(|(index, kind)| EffectCatalogItem {
            index: i32::try_from(index).unwrap_or(-1),
            name: kind.name().into(),
            detail: detail(kind).into(),
        })
        .collect();
    items.extend(super::audio_effects_ui::catalog_items(query));
    items.extend(super::plugins_ui::catalog_items(query));
    items
}

/// An effect's settings' labels and allowed ranges, in `values()` order.
/// Settings rows with owned labels.
fn labelled(rows: &[(&str, f32, f32)]) -> Vec<(String, f32, f32)> {
    rows.iter()
        .map(|&(label, low, high)| (label.to_owned(), low, high))
        .collect()
}

pub(super) fn ranges(kind: &VideoEffectKind) -> Vec<(String, f32, f32)> {
    match kind {
        VideoEffectKind::BasicColor { .. } => [
            ("Exposure", -4.0, 4.0),
            ("Contrast", -1.0, 1.0),
            ("Saturation", -1.0, 1.0),
            ("Temperature", -1.0, 1.0),
            ("Tint", -1.0, 1.0),
        ]
        .into_iter()
        .map(|(label, low, high)| (label.to_owned(), low, high))
        .collect(),
        VideoEffectKind::GaussianBlur { .. } => vec![("Radius".to_owned(), 0.0, 100.0)],
        VideoEffectKind::Sharpen { .. } => vec![("Amount".to_owned(), 0.0, 3.0)],
        VideoEffectKind::BlackAndWhite => Vec::new(),
        VideoEffectKind::Lut { .. } => vec![("Intensity".to_owned(), 0.0, 1.0)],
        VideoEffectKind::Vignette { .. } | VideoEffectKind::AntiFlicker { .. } => {
            vec![("Amount".to_owned(), 0.0, 1.0)]
        }
        VideoEffectKind::Tone { .. } => ["Highlights", "Shadows", "Whites", "Blacks"]
            .into_iter()
            .map(|label| (label.to_owned(), -1.0, 1.0))
            .collect(),
        VideoEffectKind::ShapedVignette { .. } => ["Amount", "Midpoint", "Roundness", "Feather"]
            .into_iter()
            .map(|label| (label.to_owned(), 0.0, 1.0))
            .collect(),
        // The points are moved on the Program monitor, not typed.
        VideoEffectKind::PathMask { .. } => labelled(&[
            ("Feather", 0.0, 0.5),
            ("Expansion", -0.5, 0.5),
            ("Invert", 0.0, 1.0),
        ]),
        VideoEffectKind::Mask { .. } => labelled(&[
            ("Centre X", 0.0, 1.0),
            ("Centre Y", 0.0, 1.0),
            ("Width", 0.0, 2.0),
            ("Height", 0.0, 2.0),
            ("Roundness", 0.0, 1.0),
            ("Feather", 0.0, 1.0),
            ("Invert", 0.0, 1.0),
        ]),
        VideoEffectKind::ColourMatch { .. } => [
            ("Red gain", 0.25, 4.0),
            ("Green gain", 0.25, 4.0),
            ("Blue gain", 0.25, 4.0),
            ("Red offset", -1.0, 1.0),
            ("Green offset", -1.0, 1.0),
            ("Blue offset", -1.0, 1.0),
        ]
        .into_iter()
        .map(|(label, low, high)| (label.to_owned(), low, high))
        .collect(),
        VideoEffectKind::HslSecondary { .. } => [
            ("Key hue", 0.0, 360.0),
            ("Key saturation", 0.0, 1.0),
            ("Key lightness", 0.0, 1.0),
            ("Range", 0.01, 1.0),
            ("Softness", 0.0, 1.0),
            ("Hue shift", -180.0, 180.0),
            ("Saturation", -1.0, 1.0),
            ("Brightness", -1.0, 1.0),
        ]
        .into_iter()
        .map(|(label, low, high)| (label.to_owned(), low, high))
        .collect(),
        VideoEffectKind::HueSaturation { .. } => [
            ("hue", -180.0, 180.0),
            ("saturation", -1.0, 1.0),
            ("luminance", -1.0, 1.0),
        ]
        .into_iter()
        .flat_map(|(setting, low, high)| {
            prism_project::HUE_RANGES
                .iter()
                .map(move |range| (format!("{range} {setting}"), low, high))
        })
        .collect(),
        VideoEffectKind::ColorWheels { .. } => WHEEL_NAMES
            .iter()
            .flat_map(|name| {
                [
                    (format!("{name} hue"), 0.0, 360.0),
                    (format!("{name} amount"), 0.0, 1.0),
                ]
            })
            .chain(
                WHEEL_NAMES
                    .iter()
                    .map(|name| (format!("{name} brightness"), -1.0, 1.0)),
            )
            .collect(),
        VideoEffectKind::Curves { .. } => CURVE_NAMES
            .iter()
            .flat_map(|name| {
                [0, 25, 50, 75, 100].map(|input| (format!("{name} {input}%"), 0.0, 1.0))
            })
            .collect(),
        _ => library_ranges(kind),
    }
}

/// The settings of the effects added to widen the library.
fn library_ranges(kind: &VideoEffectKind) -> Vec<(String, f32, f32)> {
    match kind {
        VideoEffectKind::Invert { .. } => labelled(&[("Amount", 0.0, 1.0)]),
        VideoEffectKind::Posterize { .. } => labelled(&[("Levels", 2.0, 32.0)]),
        VideoEffectKind::Mosaic { .. } => labelled(&[("Block size", 2.0, 200.0)]),
        VideoEffectKind::DirectionalBlur { .. } => {
            labelled(&[("Direction", 0.0, 360.0), ("Length", 0.0, 100.0)])
        }
        VideoEffectKind::Tint { .. } => labelled(&[
            ("Black red", 0.0, 1.0),
            ("Black green", 0.0, 1.0),
            ("Black blue", 0.0, 1.0),
            ("White red", 0.0, 1.0),
            ("White green", 0.0, 1.0),
            ("White blue", 0.0, 1.0),
            ("Amount", 0.0, 1.0),
        ]),
        VideoEffectKind::Flip { .. } => {
            labelled(&[("Horizontal", 0.0, 1.0), ("Vertical", 0.0, 1.0)])
        }
        VideoEffectKind::Crop { .. } => labelled(&[
            ("Left", 0.0, 1.0),
            ("Top", 0.0, 1.0),
            ("Right", 0.0, 1.0),
            ("Bottom", 0.0, 1.0),
        ]),
        VideoEffectKind::LensDistortion { .. } => labelled(&[("Curvature", -1.0, 1.0)]),
        VideoEffectKind::Gamma { .. } => labelled(&[("Gamma", 0.1, 10.0)]),
        VideoEffectKind::CornerPin { .. } => labelled(&[
            ("Top left X", -1.0, 2.0),
            ("Top left Y", -1.0, 2.0),
            ("Top right X", -1.0, 2.0),
            ("Top right Y", -1.0, 2.0),
            ("Bottom left X", -1.0, 2.0),
            ("Bottom left Y", -1.0, 2.0),
            ("Bottom right X", -1.0, 2.0),
            ("Bottom right Y", -1.0, 2.0),
        ]),
        VideoEffectKind::Vibrance { .. } => labelled(&[("Amount", -2.0, 2.0)]),
        VideoEffectKind::ChromaticAberration { .. } => labelled(&[("Amount", 0.0, 50.0)]),
        VideoEffectKind::RefineEdge { .. } => labelled(&[
            ("Choke", -20.0, 20.0),
            ("Soften", 0.0, 30.0),
            ("Contrast", 0.0, 1.0),
        ]),
        VideoEffectKind::LumaMask { .. } => labelled(&[
            ("Low", 0.0, 1.0),
            ("High", 0.0, 1.0),
            ("Softness", 0.0, 1.0),
            ("Invert", 0.0, 1.0),
        ]),
        VideoEffectKind::ColourMask { .. } => labelled(&[
            ("Key hue", 0.0, 360.0),
            ("Key saturation", 0.0, 1.0),
            ("Key lightness", 0.0, 1.0),
            ("Range", 0.01, 1.0),
            ("Softness", 0.0, 1.0),
            ("Invert", 0.0, 1.0),
        ]),
        VideoEffectKind::ChromaKey { .. } => labelled(&[
            ("Key hue", 0.0, 360.0),
            ("Key saturation", 0.0, 1.0),
            ("Key lightness", 0.0, 1.0),
            ("Similarity", 0.01, 1.0),
            ("Softness", 0.0, 1.0),
            ("Spill", 0.0, 1.0),
        ]),
        VideoEffectKind::Stabilise { .. } => {
            labelled(&[("Smoothing", 0.0, 1.0), ("Crop to fill", 0.0, 1.0)])
        }
        _ => Vec::new(),
    }
}

/// An effect's settings: label, value and allowed range.
fn settings(kind: &VideoEffectKind) -> Vec<(String, f32, f32, f32)> {
    ranges(kind)
        .into_iter()
        .zip(kind.values())
        .map(|((label, low, high), value)| (label, value, low, high))
        .collect()
}

/// `kind` with each `(setting, value)` changed, if all are in range.
pub(super) fn with_settings(
    kind: &VideoEffectKind,
    changes: &[(usize, f32)],
) -> Result<VideoEffectKind, String> {
    let ranges = ranges(kind);
    let mut values = kind.values();
    for &(index, value) in changes {
        let (label, low, high) = ranges.get(index).ok_or("That effect has no such setting")?;
        if !value.is_finite() || !(*low..=*high).contains(&value) {
            return Err(format!("{label} must be from {low} to {high}"));
        }
        values[index] = value;
    }
    kind.with_values(&values)
        .ok_or_else(|| "That effect has no such setting".to_owned())
}

/// `kind` with setting `index` changed to `value`, if it is in range.
fn with_setting(
    kind: &VideoEffectKind,
    index: usize,
    value: f32,
) -> Result<VideoEffectKind, String> {
    with_settings(kind, &[(index, value)])
}

/// For a mask that limits the next effect, the name of the effect it limits
/// (the next enabled one that is not itself a limiting mask), or "nothing"
/// when none follows. `None` for anything else.
pub(super) fn limited_name(effects: &[VideoEffect], index: usize) -> Option<String> {
    let effect = effects.get(index)?;
    if !effect.limits_next || !effect.kind.can_limit_next() {
        return None;
    }
    Some(
        effects[index + 1..]
            .iter()
            .find(|next| next.enabled && !(next.limits_next && next.kind.can_limit_next()))
            .map_or_else(|| "nothing".to_owned(), |next| next.kind.name().to_owned()),
    )
}

/// Effect Controls rows for a clip's stack; a LUT is named by its file,
/// marked when the file is missing.
pub(super) fn effect_items(
    effects: &[VideoEffect],
    luts: &std::collections::BTreeMap<prism_core::LutId, String>,
) -> Vec<EffectItem> {
    effects
        .iter()
        .enumerate()
        .map(|(index, effect)| EffectItem {
            can_limit: effect.kind.can_limit_next(),
            limits: limited_name(effects, index).unwrap_or_default().into(),
            name: match effect.kind {
                VideoEffectKind::Lut { lut, .. } => super::lut_ui::lut_title(luts.get(&lut)),
                _ => effect.kind.name().to_owned(),
            }
            .into(),
            enabled: effect.enabled,
            params: super::toolkit::list(
                settings(&effect.kind)
                    .into_iter()
                    .map(|(label, value, _, _)| EffectParam {
                        label: label.into(),
                        value: format!("{value}").into(),
                    })
                    .collect::<Vec<_>>(),
            ),
        })
        .collect()
}

/// Commands that move a clip's effect keyframes after its stack changes:
/// `moved` maps each old stack position to its new one. Keyframes of a
/// removed effect go with it (the engine drops them).
fn follow_effect_keyframes(
    project: &Project,
    sequence_id: SequenceId,
    clip: ClipRef,
    stack: Command,
    moved: impl Fn(usize) -> Option<usize>,
) -> Vec<Command> {
    let mut deletes = Vec::new();
    let mut sets = Vec::new();
    for keyframe in project.clip_keyframes(clip.clip_id) {
        let prism_project::AnimatedProperty::Effect { effect, setting } = keyframe.property else {
            continue;
        };
        let new = moved(usize::from(effect)).and_then(|new| u8::try_from(new).ok());
        if new == Some(effect) {
            continue;
        }
        deletes.push(Command::DeleteClipKeyframe {
            sequence_id,
            track_id: clip.track_id,
            clip_id: clip.clip_id,
            property: keyframe.property,
            time: keyframe.time,
        });
        let Some(new) = new else { continue };
        sets.push(Command::SetClipKeyframe {
            sequence_id,
            track_id: clip.track_id,
            clip_id: clip.clip_id,
            property: prism_project::AnimatedProperty::Effect {
                effect: new,
                setting,
            },
            time: keyframe.time,
            value: keyframe.value,
            interpolation: keyframe.interpolation,
        });
    }
    deletes.into_iter().chain([stack]).chain(sets).collect()
}

pub(super) fn remap_effect_keyframes(
    project: &Project,
    sequence_id: SequenceId,
    clip: ClipRef,
    action: &str,
    index: usize,
    stack: Command,
) -> Vec<Command> {
    follow_effect_keyframes(project, sequence_id, clip, stack, |old| match action {
        "remove" if old == index => None,
        "remove" if old > index => Some(old - 1),
        "up" if old == index => Some(index - 1),
        "up" if old + 1 == index => Some(index),
        "down" if old == index => Some(index + 1),
        "down" if old == index + 1 => Some(index),
        _ => Some(old),
    })
}

pub(super) fn first_sequence(project: &Project) -> Result<SequenceId, String> {
    project
        .active_sequence_key()
        .copied()
        .ok_or_else(|| "Open a sequence first".to_owned())
}

pub(super) fn is_video(project: &Project, sequence_id: SequenceId, clip: ClipRef) -> bool {
    project.sequences.get(&sequence_id).is_some_and(|sequence| {
        sequence
            .tracks
            .iter()
            .any(|track| track.id == clip.track_id && track.kind == TrackKind::Video)
    })
}

pub(super) fn set(sequence_id: SequenceId, clip: ClipRef, effects: Vec<VideoEffect>) -> Command {
    Command::SetClipEffects {
        sequence_id,
        track_id: clip.track_id,
        clip_id: clip.clip_id,
        effects,
    }
}

/// Restores references whose files are carried with the effect stack.
pub(super) fn restore_effect_luts<'a>(
    project: &Project,
    references: &std::collections::BTreeMap<prism_core::LutId, String>,
    effects: impl IntoIterator<Item = &'a VideoEffect>,
) -> Result<Vec<Command>, String> {
    let missing: std::collections::BTreeSet<_> = effects
        .into_iter()
        .filter_map(|effect| match effect.kind {
            VideoEffectKind::Lut { lut, .. } if project.lut_path(lut).is_none() => Some(lut),
            _ => None,
        })
        .collect();
    missing
        .into_iter()
        .map(|id| {
            let source_path = references
                .get(&id)
                .ok_or("The copied effects are missing a LUT reference")?;
            Ok(Command::AddLut {
                id,
                source_path: source_path.clone(),
            })
        })
        .collect()
}

impl NativeExportRuntime {
    /// `<target>.<rest>` of a preset drop.
    fn preset_drop(text: &str) -> Result<(i32, &str), String> {
        text.split_once('.')
            .and_then(|(target, rest)| Some((target.parse::<i32>().ok()?, rest)))
            .ok_or_else(|| "Unknown preset drop target".to_owned())
    }

    /// Runs one of the `effect.preset.*` commands, `command` without that
    /// prefix.
    fn preset_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let index = |text: &str| {
            text.parse::<usize>()
                .map_err(|_| "Unknown preset".to_owned())
        };
        let (action, rest) = command.split_once('.').unwrap_or((command, ""));
        match action {
            "save" => self.save_effect_preset(ui),
            "open" => self.open_effect_preset(ui),
            "own" => self.apply_own_preset(ui, index(rest)?, None),
            "owndrop" => {
                let (target, rest) = Self::preset_drop(rest)?;
                self.apply_own_preset(ui, index(rest)?, Some(target))
            }
            "forget" => self.forget_own_preset(ui, index(rest)?),
            "builtin" => self.apply_builtin_effect_preset(ui, rest, None),
            "drop" => {
                let (target, id) = Self::preset_drop(rest)?;
                self.apply_builtin_effect_preset(ui, id, Some(target))
            }
            _ => Err("Unknown preset action".to_owned()),
        }
    }

    /// Runs one of the `effect.*` commands.
    pub(super) fn effect_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if let Some(preset) = command.strip_prefix("effect.preset.") {
            return self.preset_command(preset, ui);
        }
        let (action, index) = command
            .strip_prefix("effect.")
            .and_then(|rest| rest.rsplit_once('.'))
            .and_then(|(action, index)| Some((action, index.parse::<usize>().ok()?)))
            .ok_or("Unknown effect action")?;
        let audio = index.checked_sub(super::audio_effects_ui::AUDIO_CATALOG_OFFSET);
        let plugin = index.checked_sub(super::plugins_ui::PLUGIN_CATALOG_OFFSET);
        let drop_target = match action.strip_prefix("drop.") {
            Some(target) => Some(Some(
                target.parse().map_err(|_| "Unknown effect drop target")?,
            )),
            None => (action == "apply").then_some(None),
        };
        if let Some(target) = drop_target {
            return match (plugin, audio) {
                (Some(plugin), _) => self.apply_plugin(ui, plugin, target),
                (None, Some(audio)) => self.apply_audio_effect(ui, audio, target),
                (None, None) => self.apply_effect(ui, index, target),
            };
        }
        if let Some(selected) = self.selected_audio_clip(ui) {
            return self.audio_stack_command(ui, selected, action, index);
        }
        let (commands, label, feedback) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Select a video clip first")?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let name = effects
                .get(index)
                .map(|effect| effect.kind.name())
                .ok_or("That effect is no longer on the clip")?;
            let (label, feedback) = match action {
                "toggle" => {
                    effects[index].enabled = !effects[index].enabled;
                    let state = if effects[index].enabled { "on" } else { "off" };
                    ("Turn effect on or off", format!("{name} turned {state}"))
                }
                "limit" if effects[index].kind.can_limit_next() => {
                    effects[index].limits_next = !effects[index].limits_next;
                    let feedback = match limited_name(&effects, index) {
                        Some(target) if target == "nothing" => {
                            format!("{name} will limit the next effect added below it")
                        }
                        Some(target) => format!("{name} now limits {target}"),
                        None => format!("{name} cuts the clip again"),
                    };
                    ("Change mask mode", feedback)
                }
                "limit" => return Err("Only a Mask or Path Mask can limit an effect".to_owned()),
                "reset" => {
                    effects[index].kind = effects[index].kind.reset();
                    ("Reset effect", format!("{name} reset"))
                }
                "remove" => {
                    effects.remove(index);
                    ("Remove effect", format!("Removed {name}"))
                }
                "up" if index > 0 => {
                    effects.swap(index, index - 1);
                    ("Reorder effects", format!("Moved {name} up"))
                }
                "down" if index + 1 < effects.len() => {
                    effects.swap(index, index + 1);
                    ("Reorder effects", format!("Moved {name} down"))
                }
                "up" | "down" => return Ok(()),
                _ => return Err("Unknown effect action".to_owned()),
            };
            let commands = remap_effect_keyframes(
                project,
                sequence_id,
                clip,
                action,
                index,
                set(sequence_id, clip, effects),
            );
            (commands, label, feedback)
        };
        self.commit_commands(ui, commands, label)?;
        self.update_inspector(ui);
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// Adds browser effect `index` to the end of each selected video clip's
    /// stack, in one step.
    fn apply_effect(
        &self,
        ui: &PrismStudio,
        index: usize,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let kind = *VIDEO_EFFECTS.get(index).ok_or("Unknown effect")?;
        self.apply_video_stack(
            ui,
            kind.name(),
            &[VideoEffect::new(kind)],
            &std::collections::BTreeMap::new(),
            drop_target,
        )
    }

    /// Appends effects to the target clips in one undoable edit.
    pub(super) fn apply_video_stack(
        &self,
        ui: &PrismStudio,
        name: &str,
        stack: &[VideoEffect],
        luts: &std::collections::BTreeMap<prism_core::LutId, String>,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let (commands, count) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let targets = if let Some(index) = drop_target {
                vec![
                    selection::clip_at(project, index)
                        .ok_or("That clip is no longer on the timeline")?,
                ]
            } else {
                selection::group_or_clip(
                    project,
                    &ui.get_selected_clips(),
                    ui.get_selected_clip_index(),
                )?
            };
            let targets: Vec<ClipRef> = targets
                .into_iter()
                .filter(|clip| is_video(project, sequence_id, *clip))
                .collect();
            if targets.is_empty() {
                return Err("Effects apply to video clips; select one first".to_owned());
            }
            let mut commands = restore_effect_luts(project, luts, stack)?;
            commands.extend(targets.iter().map(|clip| {
                let mut effects = project.clip_effects(clip.clip_id).to_vec();
                effects.extend_from_slice(stack);
                set(sequence_id, *clip, effects)
            }));
            (commands, targets.len())
        };
        self.commit_commands(ui, commands, &format!("Apply {name}"))?;
        self.update_inspector(ui);
        ui.set_feedback(
            if count == 1 {
                format!("Applied {name}")
            } else {
                format!("Applied {name} to {count} clips")
            }
            .into(),
        );
        Ok(())
    }

    /// Sets Colour Mask or Chroma Key `index`'s key on the selected clip to a colour
    /// picked from the Program picture, as one undoable step.
    pub(super) fn set_effect_key(
        &self,
        ui: &PrismStudio,
        index: usize,
        [hue, saturation, lightness]: [f32; 3],
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Select a video clip first")?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let effect = effects
                .get_mut(index)
                .filter(|effect| {
                    matches!(
                        effect.kind,
                        VideoEffectKind::ColourMask { .. } | VideoEffectKind::ChromaKey { .. }
                    )
                })
                .ok_or("That key is no longer on the clip")?;
            effect.kind =
                with_settings(&effect.kind, &[(0, hue), (1, saturation), (2, lightness)])?;
            set(sequence_id, clip, effects)
        };
        let result = self.commit(ui, command, "Pick key colour");
        self.update_inspector(ui);
        result
    }

    /// Changes setting `setting` of effect `index` on the selected clip.
    pub(super) fn edit_effect(
        &self,
        ui: &PrismStudio,
        index: i32,
        setting: i32,
        text: &str,
    ) -> Result<(), String> {
        let value: f32 = text
            .trim()
            .parse()
            .map_err(|_| format!("\"{}\" is not a number", text.trim()))?;
        if let Some(selected) = self.selected_audio_clip(ui) {
            let index = usize::try_from(index).map_err(|_| "Unknown effect")?;
            let setting = usize::try_from(setting).map_err(|_| "Unknown setting")?;
            return self.edit_audio_effect(ui, selected, index, setting, value);
        }
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Select a video clip first")?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let effect = usize::try_from(index)
                .ok()
                .and_then(|index| effects.get_mut(index))
                .ok_or("That effect is no longer on the clip")?;
            let setting = usize::try_from(setting).map_err(|_| "Unknown setting")?;
            effect.kind = with_setting(&effect.kind, setting, value)?;
            set(sequence_id, clip, effects)
        };
        let result = self.commit(ui, command, "Change effect setting");
        // Show the stored values again, also after a refused edit.
        self.update_inspector(ui);
        result
    }

    /// Filters the Effects browser.
    pub(super) fn search_effects(ui: &PrismStudio, query: &str) {
        ui.set_effect_catalog(super::toolkit::list(catalog_items(query)));
    }
}

/// Every effect name, description and setting label, every blend mode,
/// audio type, Sound control, loudness target and caption style preset: text made in the project crate that Studio shows translated.
#[cfg(test)]
pub(crate) fn core_labels() -> std::collections::BTreeSet<String> {
    let mut labels = std::collections::BTreeSet::new();
    for kind in VIDEO_EFFECTS {
        labels.insert(kind.name().to_owned());
        labels.insert(detail(&kind).to_owned());
        labels.extend(settings(&kind).into_iter().map(|(label, ..)| label));
    }
    for kind in prism_project::AUDIO_EFFECTS {
        labels.insert(kind.name().to_owned());
        labels.insert(super::audio_effects_ui::detail(&kind).to_owned());
        labels.extend(kind.ranges().iter().map(|(label, ..)| (*label).to_owned()));
    }
    labels.extend(
        prism_project::ClipBlendMode::ALL
            .into_iter()
            .map(|mode| mode.label().to_owned()),
    );
    labels.extend(
        prism_project::AudioClipType::ALL
            .into_iter()
            .map(|kind| kind.label().to_owned()),
    );
    labels.extend(
        super::sound_ui::CONTROLS
            .into_iter()
            .map(|control| control.label().to_owned()),
    );
    labels.extend(
        super::loudness_ui::TARGETS
            .iter()
            .map(|(label, _)| (*label).to_owned()),
    );
    labels.extend(
        prism_project::CaptionStyle::PRESETS
            .iter()
            .map(|(name, _)| (*name).to_owned()),
    );
    labels
}

#[cfg(test)]
mod tests {
    use super::{catalog_items, effect_search_matches, settings, with_setting};
    use prism_project::{VIDEO_EFFECTS, VideoEffectKind};

    #[test]
    fn effect_names_settings_and_blend_modes_read_in_french() {
        let missing: Vec<String> = super::core_labels()
            .into_iter()
            .filter(|label| !crate::i18n::french_has(label))
            .collect();
        assert!(missing.is_empty(), "no French for {missing:#?}");
    }

    #[test]
    fn the_browser_searches_names_and_descriptions() {
        assert_eq!(
            catalog_items("").len(),
            VIDEO_EFFECTS.len() + prism_project::AUDIO_EFFECTS.len()
        );
        let names = |query| {
            catalog_items(query)
                .into_iter()
                .map(|item| item.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("BLUR"),
            [
                "Gaussian Blur",
                "Sharpen",
                "Anti-flicker",
                "Directional Blur"
            ]
        );
        assert_eq!(
            names("distort"),
            ["Flip", "Crop", "Lens Distortion", "Corner Pin"]
        );
        assert_eq!(names("stylize mosaic"), ["Mosaic"]);
        assert_eq!(names("curve"), ["Curves"]);
        assert_eq!(names("softens picture BLUR video"), ["Gaussian Blur"]);
        assert_eq!(names("compressor AUDIO"), ["Compressor"]);
        assert!(effect_search_matches(
            "out audio fade",
            "Audio Transitions",
            "Fade Out",
            ""
        ));
        assert!(!effect_search_matches(
            "out video fade",
            "Audio Transitions",
            "Fade Out",
            ""
        ));
        assert!(names("nothing like this").is_empty());
    }

    #[test]
    fn settings_change_only_within_range() -> Result<(), String> {
        for kind in VIDEO_EFFECTS {
            for (index, (_, value, low, high)) in settings(&kind).into_iter().enumerate() {
                assert!((low..=high).contains(&value), "{}", kind.name());
                assert!(with_setting(&kind, index, high + 1.0).is_err());
            }
        }
        let colour = with_setting(&VIDEO_EFFECTS[0], 3, 0.5)?;
        assert!(matches!(
            colour,
            VideoEffectKind::BasicColor { temperature, .. } if (temperature - 0.5).abs() < f32::EPSILON
        ));
        assert_eq!(
            with_setting(&VIDEO_EFFECTS[1], 0, 101.0),
            Err("Radius must be from 0 to 100".to_owned())
        );
        assert!(with_setting(&VideoEffectKind::BlackAndWhite, 0, 0.0).is_err());
        Ok(())
    }
}

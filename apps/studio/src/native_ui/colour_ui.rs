//! The Colour panel's runtime side (`docs/QUESTIONS.md`, "Colour panel"):
//! Basic Correction, Curves and Colour Wheels each edit the selected video
//! clip's first effect of that kind, adding one at the end of its stack when
//! it has none. Each change is one `SetClipEffects`, so one undoable step.

use super::effects_ui::{first_sequence, is_video, ranges, set, with_settings};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_project::{VIDEO_EFFECTS, VideoEffect, VideoEffectKind};

/// The panel's sections: command name, the effect it edits.
const SECTIONS: [(&str, usize); 7] = [
    ("basic", 0),
    ("tone", 7),
    ("curves", 6),
    ("wheels", 5),
    ("vignette", 8),
    ("huesat", 9),
    ("secondary", 10),
];

/// The effect kind section `name` edits.
fn section_kind(name: &str) -> Option<VideoEffectKind> {
    SECTIONS
        .iter()
        .find(|(section, _)| *section == name)
        .and_then(|(_, index)| VIDEO_EFFECTS.get(*index).copied())
}

/// The values the panel shows for `template`'s kind: the first such effect
/// on the clip, else the neutral defaults.
fn shown(effects: &[VideoEffect], template: VideoEffectKind) -> Vec<f32> {
    effects
        .iter()
        .find(|effect| effect.kind.name() == template.name())
        .map_or_else(|| template.values(), |effect| effect.kind.values())
}

/// Updates Effect Controls and the Colour panel for the selected video clip.
pub(super) fn show_effects(
    ui: &PrismStudio,
    clip: Option<(&prism_project::Project, prism_core::ClipId)>,
) {
    let empty = std::collections::BTreeMap::new();
    let (effects, luts) = clip.map_or((&[] as &[VideoEffect], &empty), |(project, id)| {
        (project.clip_effects(id), project.luts())
    });
    ui.set_clip_effects(super::toolkit::list(super::effects_ui::effect_items(
        effects, luts,
    )));
    super::lut_ui::show_lut(ui, effects, luts);
    let values = |section: &str| {
        super::toolkit::list(
            section_kind(section).map_or_else(Vec::new, |kind| shown(effects, kind)),
        )
    };
    ui.set_colour_clip(clip.is_some());
    ui.set_colour_basic(values("basic"));
    ui.set_colour_tone(values("tone"));
    ui.set_colour_vignette(values("vignette"));
    ui.set_colour_huesat(values("huesat"));
    ui.set_colour_secondary(values("secondary"));
    ui.set_colour_curves(values("curves"));
    ui.set_colour_wheels(values("wheels"));
}

/// `"0=0.5,3=-1"` as `(setting, value)` pairs.
fn parse_changes(text: &str) -> Result<Vec<(usize, f32)>, String> {
    text.split(',')
        .map(|pair| {
            let (setting, value) = pair.split_once('=').ok_or("Unknown colour change")?;
            let setting = setting
                .parse::<usize>()
                .map_err(|_| "Unknown colour setting")?;
            let value = value
                .parse::<f32>()
                .map_err(|_| format!("\"{value}\" is not a number"))?;
            Ok((setting, value))
        })
        .collect()
}

impl NativeExportRuntime {
    /// `colour.set.<section>.<setting>=<value>[,…]` changes settings of the
    /// section's effect; `colour.reset.<section>` makes it neutral again.
    pub(super) fn colour_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let rest = command
            .strip_prefix("colour.")
            .ok_or("Unknown colour action")?;
        let (action, rest) = rest.split_once('.').ok_or("Unknown colour action")?;
        let (section, changes) = match action {
            "set" => {
                let (section, changes) = rest.split_once('.').ok_or("Unknown colour action")?;
                (section, Some(parse_changes(changes)?))
            }
            "reset" => (rest, None),
            _ => return Err("Unknown colour action".to_owned()),
        };
        let template = section_kind(section).ok_or("Unknown colour section")?;
        let (command, label) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let clip = selection::clip_at(project, ui.get_selected_clip_index())
                .filter(|clip| is_video(project, sequence_id, *clip))
                .ok_or("Select a video clip first")?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let existing = effects
                .iter()
                .position(|effect| effect.kind.name() == template.name());
            let label = if let Some(changes) = &changes {
                let index = existing.unwrap_or_else(|| {
                    effects.push(VideoEffect::new(template));
                    effects.len() - 1
                });
                effects[index].kind = with_settings(effects[index].kind, changes)?;
                format!("Adjust {}", template.name())
            } else {
                let Some(index) = existing else {
                    return Ok(());
                };
                effects[index].kind = template;
                format!("Reset {}", template.name())
            };
            (set(sequence_id, clip, effects), label)
        };
        let result = self.commit(ui, command, &label);
        // Show the stored values again, also after a refused change.
        self.update_inspector(ui);
        result
    }
}

/// Basic Correction's sliders: label, low and high.
/// Each slider's neutral value in section `section` (what double-click
/// restores).
pub(super) fn slider_defaults(section: &str) -> Vec<f32> {
    section_kind(section).map_or_else(Vec::new, |kind| kind.values())
}

/// The sliders of section `section`: label, low and high.
pub(super) fn sliders(section: &str) -> Vec<(String, f32, f32)> {
    section_kind(section).map_or_else(Vec::new, |kind| ranges(&kind))
}

#[cfg(test)]
mod tests {
    use super::{parse_changes, section_kind, sliders};

    #[test]
    fn sections_edit_the_matching_effects_and_changes_parse() {
        assert_eq!(
            section_kind("basic").map(|kind| kind.name()),
            Some("Basic Colour")
        );
        assert_eq!(
            section_kind("curves").map(|kind| kind.name()),
            Some("Curves")
        );
        assert_eq!(
            section_kind("wheels").map(|kind| kind.name()),
            Some("Colour Wheels")
        );
        assert_eq!(sliders("basic").len(), 5);
        assert_eq!(section_kind("tone").map(|kind| kind.name()), Some("Tone"));
        assert_eq!(sliders("tone").len(), 4);
        assert_eq!(
            section_kind("vignette").map(|kind| kind.name()),
            Some("Vignette")
        );
        assert_eq!(
            super::slider_defaults("vignette"),
            [0.5; 4],
            "double-click restores 0.5"
        );
        assert_eq!(super::slider_defaults("tone"), [0.0; 4]);
        assert_eq!(
            section_kind("huesat").map(|kind| kind.name()),
            Some("Hue/Saturation")
        );
        assert_eq!(super::slider_defaults("huesat"), [0.0; 18]);
        assert_eq!(
            section_kind("secondary").map(|kind| kind.name()),
            Some("HSL Secondary")
        );
        assert_eq!(sliders("secondary").len(), 8);
        assert_eq!(sliders("basic")[0], ("Exposure".to_owned(), -4.0, 4.0));
        assert_eq!(parse_changes("0=0.5,3=-1"), Ok(vec![(0, 0.5), (3, -1.0)]));
        assert!(parse_changes("0=").is_err());
        assert!(parse_changes("x=1").is_err());
    }
}

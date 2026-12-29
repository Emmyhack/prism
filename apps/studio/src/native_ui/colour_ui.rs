//! The Colour panel's runtime side (`docs/QUESTIONS.md`, "Colour panel"):
//! Basic Correction, Curves and Colour Wheels each edit the selected video
//! clip's first effect of that kind, adding one at the end of its stack when
//! it has none. Each change is one `SetClipEffects`, so one undoable step.

use super::effects_ui::{first_sequence, is_video, ranges, set, with_settings};
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_project::{VIDEO_EFFECTS, VideoEffect, VideoEffectKind};

/// The panel's sections: command name, the effect it edits.
const SECTIONS: [(&str, usize); 8] = [
    ("basic", 0),
    ("tone", 7),
    ("curves", 6),
    ("wheels", 5),
    ("vignette", 8),
    ("huesat", 9),
    ("secondary", 10),
    ("match", 11),
];

/// The HSL Secondary key (hue in degrees, saturation and lightness 0 to 1)
/// for the colour around `uv` (0 to 1 across and down) in `image`: the mean
/// of up to 5 by 5 pixels, so one noisy pixel does not decide it.
pub(super) fn key_at(image: &egui::ColorImage, uv: egui::Pos2) -> Option<[f32; 3]> {
    let [width, height] = image.size;
    if width == 0 || height == 0 || !(0.0..=1.0).contains(&uv.x) || !(0.0..=1.0).contains(&uv.y) {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let (x, y) = (
        ((uv.x * width as f32) as usize).min(width - 1),
        ((uv.y * height as f32) as usize).min(height - 1),
    );
    let mut sum = [0.0_f32; 3];
    let mut count = 0.0_f32;
    for row in y.saturating_sub(2)..(y + 3).min(height) {
        for column in x.saturating_sub(2)..(x + 3).min(width) {
            let pixel = image.pixels[row * width + column];
            for (total, channel) in sum.iter_mut().zip([pixel.r(), pixel.g(), pixel.b()]) {
                *total += f32::from(channel) / 255.0;
            }
            count += 1.0;
        }
    }
    let [red, green, blue] = sum.map(|total| total / count);
    let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
    let lightness = f32::midpoint(high, low);
    let chroma = high - low;
    if chroma < 1e-4 {
        return Some([0.0, 0.0, lightness]);
    }
    let saturation = (chroma / (1.0 - (2.0 * lightness - 1.0).abs())).min(1.0);
    let sector = if (high - red).abs() < f32::EPSILON {
        ((green - blue) / chroma).rem_euclid(6.0)
    } else if (high - green).abs() < f32::EPSILON {
        (blue - red) / chroma + 2.0
    } else {
        (red - green) / chroma + 4.0
    };
    Some([(sector * 60.0).rem_euclid(360.0), saturation, lightness])
}

/// The names of the effect kinds the Colour panel's sections edit: with
/// LUTs, what a grade is made of (#729).
pub(super) fn grade_kind_names() -> Vec<&'static str> {
    SECTIONS
        .iter()
        .filter_map(|(_, index)| VIDEO_EFFECTS.get(*index).map(VideoEffectKind::name))
        .collect()
}

/// The effect kind section `name` edits.
fn section_kind(name: &str) -> Option<VideoEffectKind> {
    SECTIONS
        .iter()
        .find(|(section, _)| *section == name)
        .and_then(|(_, index)| VIDEO_EFFECTS.get(*index).copied())
}

/// The values the panel shows for `template`'s kind: the first such effect
/// on the clip, else the neutral defaults.
fn shown(effects: &[VideoEffect], template: &VideoEffectKind) -> Vec<f32> {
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
            section_kind(section).map_or_else(Vec::new, |kind| shown(effects, &kind)),
        )
    };
    ui.set_colour_clip(clip.is_some());
    let blend = clip.map_or(prism_project::ClipBlendMode::Normal, |(project, id)| {
        project.clip_blend_mode(id)
    });
    ui.set_clip_blend_mode(blend.name().into());
    ui.set_colour_basic(values("basic"));
    ui.set_colour_tone(values("tone"));
    ui.set_colour_vignette(values("vignette"));
    ui.set_colour_huesat(values("huesat"));
    ui.set_colour_secondary(values("secondary"));
    ui.set_colour_match(values("match"));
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
                effects[index].kind = with_settings(&effects[index].kind, changes)?;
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

/// Mean and standard deviation of red, green and blue (0 to 1) over
/// `pixels`; `None` for an empty frame.
fn channel_stats(pixels: &[egui::Color32]) -> Option<[(f32, f32); 3]> {
    if pixels.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let count = pixels.len() as f64;
    let mut stats = [(0.0_f32, 0.0_f32); 3];
    for (channel, slot) in stats.iter_mut().enumerate() {
        let value = |pixel: &egui::Color32| f64::from(pixel.to_array()[channel]) / 255.0;
        let mean = pixels.iter().map(value).sum::<f64>() / count;
        let variance = pixels
            .iter()
            .map(|pixel| (value(pixel) - mean).powi(2))
            .sum::<f64>()
            / count;
        #[allow(clippy::cast_possible_truncation)]
        {
            *slot = (mean as f32, variance.sqrt() as f32);
        }
    }
    Some(stats)
}

/// The gain and offset per channel that give `current` the reference's
/// mean and spread (a per-channel version of Reinhard's colour transfer).
/// `current` was measured with `applied` (the clip's present match) in
/// effect, so that is undone first and matching twice does not compound.
/// Gains stay within 0.25 to 4 and offsets within -1 to 1.
pub(super) fn match_parameters(
    reference: &[egui::Color32],
    current: &[egui::Color32],
    applied: ([f32; 3], [f32; 3]),
) -> Option<([f32; 3], [f32; 3])> {
    let (reference, current) = (channel_stats(reference)?, channel_stats(current)?);
    let mut gain = [1.0; 3];
    let mut offset = [0.0; 3];
    for channel in 0..3 {
        let (applied_gain, applied_offset) = (applied.0[channel], applied.1[channel]);
        // Statistics of the clip before its present match.
        let before_mean = (current[channel].0 - applied_offset) / applied_gain;
        let before_spread = current[channel].1 / applied_gain;
        let new_gain = if before_spread > 1e-3 {
            (reference[channel].1 / before_spread).clamp(0.25, 4.0)
        } else {
            1.0
        };
        gain[channel] = new_gain;
        offset[channel] = (reference[channel].0 - new_gain * before_mean).clamp(-1.0, 1.0);
    }
    Some((gain, offset))
}

#[cfg(test)]
mod tests {
    use super::{key_at, parse_changes, section_kind, sliders};

    #[test]
    fn the_key_is_the_mean_colour_around_the_point() {
        let image = |colours: &dyn Fn(usize, usize) -> [u8; 3]| {
            let pixels = (0..100)
                .map(|index| {
                    let [r, g, b] = colours(index % 10, index / 10);
                    egui::Color32::from_rgb(r, g, b)
                })
                .collect();
            egui::ColorImage::new([10, 10], pixels)
        };
        let key = |image: &egui::ColorImage, x: f32, y: f32| key_at(image, egui::pos2(x, y));
        let close = |found: Option<[f32; 3]>, wanted: [f32; 3]| {
            found.is_some_and(|found| {
                found
                    .iter()
                    .zip(wanted)
                    .all(|(found, wanted)| (found - wanted).abs() < 0.01)
            })
        };
        let red = image(&|_, _| [255, 0, 0]);
        assert!(close(key(&red, 0.5, 0.5), [0.0, 1.0, 0.5]));
        assert!(close(
            key(&image(&|_, _| [0, 255, 0]), 0.0, 1.0),
            [120.0, 1.0, 0.5]
        ));
        assert!(close(
            key(&image(&|_, _| [64, 64, 192]), 0.5, 0.5),
            [240.0, 0.5, 0.502]
        ));
        assert!(close(
            key(&image(&|_, _| [128, 128, 128]), 0.5, 0.5),
            [0.0, 0.0, 0.502]
        ));
        // One stray pixel in the 5 by 5 patch barely moves the key.
        let speck = image(&|x, y| {
            if (x, y) == (5, 5) {
                [0, 0, 255]
            } else {
                [255, 0, 0]
            }
        });
        let found = key(&speck, 0.55, 0.55).unwrap_or_default();
        assert!(found[0] > 350.0 || found[0] < 1.0, "{found:?}");
        assert!(key(&red, 1.5, 0.5).is_none());
        assert!(key(&egui::ColorImage::new([0, 0], Vec::new()), 0.5, 0.5).is_none());
    }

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
        assert_eq!(
            super::slider_defaults("match"),
            [1.0, 1.0, 1.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(sliders("basic")[0], ("Exposure".to_owned(), -4.0, 4.0));
        assert_eq!(parse_changes("0=0.5,3=-1"), Ok(vec![(0, 0.5), (3, -1.0)]));
        assert!(parse_changes("0=").is_err());
        assert!(parse_changes("x=1").is_err());
    }

    #[test]
    fn matching_gives_the_current_frame_the_references_mean_and_spread() {
        use egui::Color32;
        // A dark, flat frame and a brighter, more contrasting reference.
        let current: Vec<Color32> = [40_u8, 60, 80, 60]
            .iter()
            .map(|value| Color32::from_rgb(*value, *value / 2, 100))
            .collect();
        let reference: Vec<Color32> = [100_u8, 180, 140, 140]
            .iter()
            .map(|value| Color32::from_rgb(*value, *value, 100))
            .collect();
        let identity = ([1.0; 3], [0.0; 3]);
        let Some((gain, offset)) = super::match_parameters(&reference, &current, identity) else {
            panic!("frames have pixels");
        };
        // Applying the match to the current frame reproduces the reference's
        // red statistics.
        let red: Vec<f32> = [40.0_f32, 60.0, 80.0, 60.0]
            .iter()
            .map(|value| value / 255.0 * gain[0] + offset[0])
            .collect();
        let mean = red.iter().sum::<f32>() / 4.0;
        assert!((mean - 140.0 / 255.0).abs() < 1e-3, "{mean}");
        // A flat channel (blue is 100 everywhere) keeps gain 1.
        assert!((gain[2] - 1.0).abs() < f32::EPSILON);
        // Matching again from the already-matched frame changes nothing.
        let matched: Vec<Color32> = current
            .iter()
            .map(|pixel| {
                let [r, g, b, _] = pixel.to_array();
                let apply = |value: u8, channel: usize| {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let out = ((f32::from(value) / 255.0 * gain[channel] + offset[channel])
                        .clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    out
                };
                Color32::from_rgb(apply(r, 0), apply(g, 1), apply(b, 2))
            })
            .collect();
        let Some((again, _)) = super::match_parameters(&reference, &matched, (gain, offset)) else {
            panic!("frames have pixels");
        };
        assert!((again[0] - gain[0]).abs() < 0.02, "{again:?} vs {gain:?}");
        assert!(super::match_parameters(&[], &current, identity).is_none());
    }
}

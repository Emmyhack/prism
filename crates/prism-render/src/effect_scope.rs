//! Masks that limit an effect (`docs/QUESTIONS.md`, "Masks that limit an
//! effect"): the effect runs on a copy of the picture and is merged back
//! only inside the masks, so the rest of the clip is untouched. Several
//! masks limiting one effect combine: the effect shows inside any of them.

use crate::effects::mask;
use prism_project::VideoEffectKind;
use std::fmt::Write as _;

/// Appends `effect` (compiled filters starting with a comma) limited to the
/// inside of `masks` (Mask or Path Mask kinds). `labels` prefixes the graph
/// links. An empty effect, or no usable mask, adds nothing.
pub(crate) fn limited(chain: &mut String, labels: &str, masks: &[VideoEffectKind], effect: &str) {
    if effect.is_empty() || masks.is_empty() {
        return;
    }
    let mut coverages = Vec::new();
    for (index, kind) in masks.iter().enumerate() {
        let mut fragment = String::new();
        let mask_labels = format!("{labels}m{index}");
        match kind {
            VideoEffectKind::Mask { .. } => mask(&mut fragment, &mask_labels, &kind.values()),
            VideoEffectKind::PathMask { .. } => {
                crate::path_mask::path_mask_effect(&mut fragment, &mask_labels, kind);
            }
            _ => {}
        }
        if !fragment.is_empty() {
            coverages.push(fragment);
        }
    }
    if coverages.is_empty() {
        // No coverage could be built (a path mask's picture failed): leave
        // the effect out rather than apply it everywhere.
        return;
    }
    // [o] the picture as it is, [f] the copy the effect runs on, [c] the
    // copy the masks shape: made opaque, so each mask leaves its coverage
    // in the alpha channel.
    let _ = write!(
        chain,
        ",format=gbrap,split=3[{labels}o][{labels}f][{labels}c];\
         [{labels}f]null{effect},format=gbrap[{labels}e];\
         [{labels}c]format=rgb24,format=rgba"
    );
    if coverages.len() > 1 {
        let _ = write!(chain, ",split={}", coverages.len());
        for index in 0..coverages.len() {
            let _ = write!(chain, "[{labels}c{index}]");
        }
    }
    for (index, fragment) in coverages.iter().enumerate() {
        if coverages.len() > 1 {
            let _ = write!(chain, ";[{labels}c{index}]null");
        }
        let _ = write!(chain, "{fragment}[{labels}g{index}]");
    }
    // Inside any mask: the brightest coverage wins.
    let mut union = format!("{labels}g0");
    for index in 1..coverages.len() {
        let next = format!("{labels}u{index}");
        let _ = write!(
            chain,
            ";[{union}][{labels}g{index}]blend=all_mode=lighten[{next}]"
        );
        union = next;
    }
    // The coverage into every plane (staying RGB, so no range conversion
    // touches the feather), then the effect's picture where it is 1 and the
    // untouched picture where it is 0.
    let _ = write!(
        chain,
        ";[{union}]colorchannelmixer=rr=0:ra=1:gg=0:ga=1:bb=0:ba=1:aa=1,format=gbrap[{labels}k];\
         [{labels}o][{labels}e][{labels}k]maskedmerge,format=rgba"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASK: VideoEffectKind = VideoEffectKind::Mask {
        center_x: 0.25,
        center_y: 0.5,
        width: 0.5,
        height: 1.0,
        roundness: 0.0,
        feather: 0.0,
        invert: 0.0,
    };

    #[test]
    fn a_limited_effect_runs_on_a_copy_merged_inside_the_masks() {
        let mut chain = String::new();
        limited(&mut chain, "x_s1", &[MASK], ",hue=s=0");
        assert!(chain.starts_with(",format=gbrap,split=3[x_s1o][x_s1f][x_s1c]"));
        assert!(chain.contains("[x_s1f]null,hue=s=0,format=gbrap[x_s1e]"));
        assert!(chain.ends_with("[x_s1o][x_s1e][x_s1k]maskedmerge,format=rgba"));
        assert!(!chain.contains("lighten"), "one mask needs no union");

        let mut two = String::new();
        limited(&mut two, "y", &[MASK, MASK], ",hue=s=0");
        assert!(two.contains(",split=2[yc0][yc1]"));
        assert!(two.contains("[yg0][yg1]blend=all_mode=lighten[yu1]"));
        assert!(two.contains("[yu1]colorchannelmixer"));
    }

    #[test]
    fn nothing_is_added_without_an_effect_or_a_mask() {
        let mut chain = String::new();
        limited(&mut chain, "z", &[MASK], "");
        limited(&mut chain, "z", &[], ",hue=s=0");
        limited(
            &mut chain,
            "z",
            &[VideoEffectKind::BlackAndWhite],
            ",hue=s=0",
        );
        assert!(chain.is_empty());
    }
}

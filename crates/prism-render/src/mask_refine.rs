//! Mask effects that work on the clip's transparency (`docs/QUESTIONS.md`,
//! "Masks, step 12"): Refine Edge tidies the edge earlier masks and keys
//! left, Luma Mask keeps a brightness range and Colour Mask keeps the
//! colours near a key. Each is a graph branch that ends in `alphamerge`, so
//! it composes with the masks above and below it in the stack.

use crate::effects::filter_path;
use prism_project::{SecondaryKey, VideoEffectKind};
use std::fmt::Write as _;

/// The most erosion or dilation passes Refine Edge runs.
const MOST_CHOKE_PASSES: f64 = 40.0;

/// Adds a mask effect's branch to `chain`; false for other kinds.
pub(crate) fn mask_effect(
    chain: &mut String,
    labels: &str,
    kind: &VideoEffectKind,
    pixel_scale: f64,
) -> bool {
    match *kind {
        VideoEffectKind::RefineEdge {
            choke,
            soften,
            contrast,
        } => refine_edge(chain, labels, [choke, soften, contrast], pixel_scale),
        VideoEffectKind::LumaMask {
            low,
            high,
            softness,
            invert,
        } => luma_mask(chain, labels, [low, high, softness, invert]),
        VideoEffectKind::ColourMask { key, invert } => colour_mask(chain, labels, key, invert),
        _ => return false,
    }
    true
}

/// A mask effect's branch, or else a stylize effect's filters.
pub(crate) fn mask_or_stylize(
    chain: &mut String,
    kind: &VideoEffectKind,
    pixel_scale: f64,
    (scope, position): (&str, usize),
) {
    let labels = format!("{scope}_r{position}");
    if !mask_effect(chain, &labels, kind, pixel_scale) {
        _ = crate::stylize::stylize(chain, kind, pixel_scale);
    }
}

/// Choke by eroding (or spreading by dilating) the alpha one pixel a pass,
/// soften with a blur, then steepen with a curve about half coverage.
fn refine_edge(
    chain: &mut String,
    labels: &str,
    [choke, soften, contrast]: [f32; 3],
    pixel_scale: f64,
) {
    let mut steps = Vec::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let passes = (f64::from(choke.abs()) * pixel_scale)
        .round()
        .min(MOST_CHOKE_PASSES) as usize;
    let pass = if choke > 0.0 { "erosion" } else { "dilation" };
    steps.extend(std::iter::repeat_n(pass.to_owned(), passes));
    let sigma = f64::from(soften) * pixel_scale / 2.0;
    if sigma > 0.0 {
        steps.push(format!("gblur=sigma={sigma:.6}"));
    }
    if contrast > 0.0 {
        let gain = 1.0 + f64::from(contrast) * 15.0;
        steps.push(format!(
            "lut=y={}",
            filter_path(&format!("clip((val-128)*{gain:.6}+128,0,255)"))
        ));
    }
    if steps.is_empty() {
        return;
    }
    let _ = write!(
        chain,
        ",format=rgba,split=2[{labels}a][{labels}c];\
         [{labels}a]alphaextract,{}[{labels}m];\
         [{labels}c][{labels}m]alphamerge",
        steps.join(",")
    );
}

/// Multiplies the clip's alpha by a grey coverage picture made from a copy.
fn multiply_alpha(chain: &mut String, labels: &str, coverage: &str) {
    let _ = write!(
        chain,
        ",format=rgba,split=3[{labels}a][{labels}b][{labels}c];\
         [{labels}b]{coverage}[{labels}m];\
         [{labels}a]alphaextract[{labels}k];\
         [{labels}k][{labels}m]blend=all_mode=multiply[{labels}n];\
         [{labels}c][{labels}n]alphamerge"
    );
}

/// Coverage 1 inside the brightness range, fading to 0 over `softness`
/// either side, mixed with its opposite by `invert`.
fn luma_mask(chain: &mut String, labels: &str, [low, high, softness, invert]: [f32; 4]) {
    let soft = softness.max(0.001);
    let inside = format!(
        "clip((val/255-{:.6})/{soft:.6},0,1)*clip(({:.6}-val/255)/{soft:.6},0,1)",
        low - soft,
        high + soft
    );
    let coverage = format!(
        "255*(({inside})*{keep:.6}+(1-({inside}))*{invert:.6})",
        keep = 1.0 - invert
    );
    multiply_alpha(
        chain,
        labels,
        &format!("format=gray,lut=y={}", filter_path(&coverage)),
    );
}

/// `colorkey` clears the key colour in a copy, so the copy's alpha is the
/// selection's opposite; the curve turns it round, mixed by `invert`.
fn colour_mask(chain: &mut String, labels: &str, key: SecondaryKey, invert: f32) {
    let [red, green, blue] = key.rgb();
    let coverage = format!(
        "255*((1-val/255)*{keep:.6}+(val/255)*{invert:.6})",
        keep = 1.0 - invert
    );
    multiply_alpha(
        chain,
        labels,
        &format!(
            "colorkey=color=0x{red:02x}{green:02x}{blue:02x}:similarity={:.6}:blend={:.6},\
             alphaextract,lut=y={}",
            key.range,
            key.softness,
            filter_path(&coverage)
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compiled(kind: &VideoEffectKind) -> String {
        let mut chain = String::new();
        assert!(mask_effect(&mut chain, "t", kind, 1.0));
        chain
    }

    #[test]
    fn refine_edge_chokes_spreads_softens_and_hardens() {
        let neutral = VideoEffectKind::RefineEdge {
            choke: 0.0,
            soften: 0.0,
            contrast: 0.0,
        };
        assert!(compiled(&neutral).is_empty());
        let choked = compiled(&VideoEffectKind::RefineEdge {
            choke: 3.0,
            soften: 4.0,
            contrast: 0.5,
        });
        assert_eq!(choked.matches("erosion").count(), 3);
        assert!(choked.contains("gblur=sigma=2.000000"));
        assert!(choked.contains("lut=y="));
        assert!(choked.ends_with("alphamerge"));
        let spread = compiled(&VideoEffectKind::RefineEdge {
            choke: -2.0,
            soften: 0.0,
            contrast: 0.0,
        });
        assert_eq!(spread.matches("dilation").count(), 2);
    }

    #[test]
    fn luma_and_colour_masks_multiply_the_alpha() {
        let luma = compiled(&VideoEffectKind::LumaMask {
            low: 0.5,
            high: 1.0,
            softness: 0.1,
            invert: 0.0,
        });
        assert!(luma.contains("format=gray,lut=y="));
        assert!(luma.contains("blend=all_mode=multiply"));
        let colour = compiled(&VideoEffectKind::ColourMask {
            key: SecondaryKey::DEFAULT,
            invert: 1.0,
        });
        assert!(colour.contains("colorkey=color=0xcc3333"));
        assert!(colour.ends_with("alphamerge"));
        assert!(!mask_effect(
            &mut String::new(),
            "t",
            &VideoEffectKind::FindEdges,
            1.0
        ));
    }
}

//! The stylize, distort and colour effects added to widen the library
//! (`docs/QUESTIONS.md`, "Effect library"), each as `FFmpeg` filters. Every
//! one depends only on the frame itself, so export, preview and playback
//! agree, and sizes in pixels scale with the preview.

use crate::effects::filter_path;
use prism_project::{UNPINNED_CORNERS, VideoEffectKind};
use std::fmt::Write as _;

/// Appends `kind`'s filters to `chain`; returns false for kinds this module
/// does not handle. Settings that change nothing add nothing.
pub(crate) fn stylize(chain: &mut String, kind: &VideoEffectKind, pixel_scale: f64) -> bool {
    match *kind {
        VideoEffectKind::Invert { amount } => invert(chain, amount),
        VideoEffectKind::Posterize { levels } => posterize(chain, levels),
        VideoEffectKind::Mosaic { size } => {
            let size = pixels(size, pixel_scale).max(1);
            if size > 1 {
                let _ = write!(chain, ",pixelize=w={size}:h={size}");
            }
        }
        VideoEffectKind::DirectionalBlur { angle, length } => {
            let radius = f64::from(length) * pixel_scale;
            if radius > 0.0 {
                let _ = write!(chain, ",dblur=angle={angle:.6}:radius={radius:.6}");
            }
        }
        VideoEffectKind::Tint {
            black,
            white,
            amount,
        } => tint(chain, black, white, amount),
        VideoEffectKind::Flip {
            horizontal,
            vertical,
        } => {
            if horizontal >= 0.5 {
                chain.push_str(",hflip");
            }
            if vertical >= 0.5 {
                chain.push_str(",vflip");
            }
        }
        VideoEffectKind::Crop {
            left,
            top,
            right,
            bottom,
        } => crop(chain, [left, top, right, bottom]),
        VideoEffectKind::FindEdges => chain.push_str(",edgedetect=mode=colormix"),
        VideoEffectKind::Emboss => {
            chain.push_str(",format=yuv444p,hue=s=0,convolution=0m=-1 -1 0 -1 0 1 0 1 1:0bias=128");
        }
        VideoEffectKind::LensDistortion { curvature } => {
            if curvature != 0.0 {
                let _ = write!(chain, ",lenscorrection=k1={curvature:.6}:i=bilinear");
            }
        }
        VideoEffectKind::Gamma { gamma } => {
            if (gamma - 1.0).abs() > 1e-6 {
                let _ = write!(chain, ",eq=gamma={gamma:.6}");
            }
        }
        VideoEffectKind::CornerPin { corners } => corner_pin(chain, corners),
        VideoEffectKind::Vibrance { amount } => {
            if amount != 0.0 {
                let _ = write!(chain, ",vibrance=intensity={amount:.6}");
            }
        }
        VideoEffectKind::ChromaticAberration { amount } => {
            let shift = pixels(amount, pixel_scale);
            if shift > 0 {
                let _ = write!(chain, ",rgbashift=rh=-{shift}:bh={shift}:edge=smear");
            }
        }
        _ => return false,
    }
    true
}

/// `value` sequence pixels at the preview's scale, rounded.
fn pixels(value: f32, pixel_scale: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let pixels = (f64::from(value) * pixel_scale).round() as i64;
    pixels.max(0)
}

/// The same lookup expression for red, green and blue.
fn lut_rgb(chain: &mut String, expression: &str) {
    let expression = filter_path(expression);
    let _ = write!(
        chain,
        ",lutrgb=r={expression}:g={expression}:b={expression}"
    );
}

fn invert(chain: &mut String, amount: f32) {
    if amount > 0.0 {
        lut_rgb(
            chain,
            &format!("val+(maxval-2*val)*{:.6}", amount.clamp(0.0, 1.0)),
        );
    }
}

fn posterize(chain: &mut String, levels: f32) {
    #[allow(clippy::cast_possible_truncation)]
    let steps = (levels.round() as i64).clamp(2, 32) - 1;
    lut_rgb(
        chain,
        &format!("floor(val*{steps}/maxval+0.5)*maxval/{steps}"),
    );
}

/// `out = (1 - amount) × in + amount × (black + (white - black) × luma)`:
/// a channel mix for the part that follows the picture, then a constant.
fn tint(chain: &mut String, black: [f32; 3], white: [f32; 3], amount: f32) {
    const LUMA: [f32; 3] = [0.299, 0.587, 0.114];
    if amount <= 0.0 {
        return;
    }
    let mut mix = String::new();
    for (channel, name) in ["r", "g", "b"].into_iter().enumerate() {
        let spread = amount * (white[channel] - black[channel]);
        for (source, source_name) in ["r", "g", "b"].into_iter().enumerate() {
            let keep = if source == channel { 1.0 - amount } else { 0.0 };
            let weight = keep + spread * LUMA[source];
            let _ = write!(mix, "{name}{source_name}={weight:.6}:");
        }
    }
    let _ = write!(chain, ",colorchannelmixer={}", mix.trim_end_matches(':'));
    if black.iter().any(|&value| value > 0.0) {
        let offsets = black.map(|value| value * amount);
        let _ = write!(
            chain,
            ",lutrgb=r={}:g={}:b={}",
            filter_path(&format!("clip(val+{:.6}*maxval,0,maxval)", offsets[0])),
            filter_path(&format!("clip(val+{:.6}*maxval,0,maxval)", offsets[1])),
            filter_path(&format!("clip(val+{:.6}*maxval,0,maxval)", offsets[2])),
        );
    }
}

/// Clears the cropped edges to transparent.
fn crop(chain: &mut String, [left, top, right, bottom]: [f32; 4]) {
    if [left, top, right, bottom].iter().all(|&value| value <= 0.0) {
        return;
    }
    chain.push_str(",format=rgba");
    let boxes = [
        format!("x=0:y=0:w=iw*{left:.6}:h=ih"),
        format!("x=0:y=0:w=iw:h=ih*{top:.6}"),
        format!("x=iw*(1-{right:.6}):y=0:w=iw:h=ih"),
        format!("x=0:y=ih*(1-{bottom:.6}):w=iw:h=ih"),
    ];
    for (value, geometry) in [left, top, right, bottom].into_iter().zip(boxes) {
        if value > 0.0 {
            let _ = write!(chain, ",drawbox={geometry}:color=black@0:t=fill:replace=1");
        }
    }
}

/// Moves the corners; a transparent one-pixel border first, so the area
/// outside the moved picture is transparent instead of smeared edge pixels.
fn corner_pin(chain: &mut String, corners: [f32; 8]) {
    let unmoved = corners
        .iter()
        .zip(UNPINNED_CORNERS)
        .all(|(value, default)| (value - default).abs() < 1e-6);
    if unmoved {
        return;
    }
    chain.push_str(",format=rgba,drawbox=x=0:y=0:w=iw:h=ih:color=black@0:t=1:replace=1");
    chain.push_str(",perspective=");
    for (corner, pair) in corners.chunks(2).enumerate() {
        let _ = write!(
            chain,
            "x{corner}=W*{:.6}:y{corner}=H*{:.6}:",
            pair[0], pair[1]
        );
    }
    chain.push_str("sense=destination:interpolation=linear");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters(kind: &VideoEffectKind, pixel_scale: f64) -> String {
        let mut chain = String::new();
        assert!(stylize(&mut chain, kind, pixel_scale));
        chain
    }

    #[test]
    fn neutral_settings_add_nothing() {
        for kind in [
            VideoEffectKind::Invert { amount: 0.0 },
            VideoEffectKind::DirectionalBlur {
                angle: 45.0,
                length: 0.0,
            },
            VideoEffectKind::Tint {
                black: [0.0; 3],
                white: [1.0; 3],
                amount: 0.0,
            },
            VideoEffectKind::Flip {
                horizontal: 0.0,
                vertical: 0.0,
            },
            VideoEffectKind::Crop {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            VideoEffectKind::LensDistortion { curvature: 0.0 },
            VideoEffectKind::Gamma { gamma: 1.0 },
            VideoEffectKind::CornerPin {
                corners: UNPINNED_CORNERS,
            },
            VideoEffectKind::Vibrance { amount: 0.0 },
            VideoEffectKind::ChromaticAberration { amount: 0.0 },
        ] {
            assert_eq!(filters(&kind, 1.0), "", "{kind:?}");
        }
    }

    #[test]
    fn pixel_sizes_follow_the_preview_scale() {
        assert_eq!(
            filters(&VideoEffectKind::Mosaic { size: 20.0 }, 0.5),
            ",pixelize=w=10:h=10"
        );
        assert_eq!(
            filters(&VideoEffectKind::ChromaticAberration { amount: 6.0 }, 0.5),
            ",rgbashift=rh=-3:bh=3:edge=smear"
        );
        assert_eq!(
            filters(
                &VideoEffectKind::DirectionalBlur {
                    angle: 90.0,
                    length: 10.0
                },
                0.5
            ),
            ",dblur=angle=90.000000:radius=5.000000"
        );
    }

    #[test]
    fn flips_and_crops_touch_only_what_is_set() {
        assert_eq!(
            filters(
                &VideoEffectKind::Flip {
                    horizontal: 1.0,
                    vertical: 1.0
                },
                1.0
            ),
            ",hflip,vflip"
        );
        let crop = filters(
            &VideoEffectKind::Crop {
                left: 0.25,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            1.0,
        );
        assert_eq!(
            crop,
            ",format=rgba,drawbox=x=0:y=0:w=iw*0.250000:h=ih:color=black@0:t=fill:replace=1"
        );
    }

    #[test]
    fn a_full_tint_from_black_to_white_is_a_grey_mix() {
        let tint = filters(
            &VideoEffectKind::Tint {
                black: [0.0; 3],
                white: [1.0; 3],
                amount: 1.0,
            },
            1.0,
        );
        assert!(
            tint.starts_with(",colorchannelmixer=rr=0.299000:rg=0.587000:rb=0.114000:"),
            "{tint}"
        );
        assert!(!tint.contains("lutrgb"), "no offset without a black colour");
        assert!(!stylize(
            &mut String::new(),
            &VideoEffectKind::BlackAndWhite,
            1.0
        ));
    }
}

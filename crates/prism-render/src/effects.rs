//! Video effects as `FFmpeg` filters (`docs/QUESTIONS.md`, "Video effects").
//! Export, the paused Program preview and playback all use this compiler,
//! so they agree.

use prism_project::{
    CURVE_INPUTS, ColorWheel, IDENTITY_CURVE, ToneCurve, VideoEffect, VideoEffectKind,
};
use std::fmt::Write as _;

/// Compiles a clip's enabled effects, in stack order, into filters to append
/// to a chain: empty when nothing applies, otherwise starting with a comma.
///
/// `pixel_scale` is the output height over the sequence frame height, so a
/// blur keeps its look in a smaller preview (1 for export).
#[must_use]
pub fn ffmpeg_effect_filters(effects: &[VideoEffect], pixel_scale: f64) -> String {
    let mut chain = String::new();
    for effect in effects.iter().filter(|effect| effect.enabled) {
        match effect.kind {
            VideoEffectKind::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => basic_color(
                &mut chain,
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            ),
            VideoEffectKind::GaussianBlur { radius } => {
                let sigma = f64::from(radius) * pixel_scale / 2.0;
                if sigma > 0.0 {
                    let _ = write!(chain, ",gblur=sigma={sigma:.6}");
                }
            }
            VideoEffectKind::Sharpen { amount } => {
                if amount > 0.0 {
                    let _ = write!(chain, ",unsharp=5:5:{amount:.6}:5:5:0");
                }
            }
            VideoEffectKind::BlackAndWhite => chain.push_str(",hue=s=0"),
            VideoEffectKind::Vignette { amount } => {
                if amount > 0.0 {
                    let angle = f64::from(amount) * std::f64::consts::FRAC_PI_2;
                    let _ = write!(chain, ",vignette=angle={angle:.6}");
                }
            }
            VideoEffectKind::ColorWheels { wheels } => color_wheels(&mut chain, wheels),
            VideoEffectKind::Curves { curves } => tone_curves(&mut chain, curves),
        }
    }
    chain
}

fn basic_color(
    chain: &mut String,
    exposure: f32,
    contrast: f32,
    saturation: f32,
    temperature: f32,
    tint: f32,
) {
    if exposure != 0.0 {
        let _ = write!(chain, ",exposure=exposure={exposure:.6}");
    }
    if contrast != 0.0 || saturation != 0.0 {
        let _ = write!(
            chain,
            ",eq=contrast={:.6}:saturation={:.6}",
            1.0 + contrast,
            1.0 + saturation
        );
    }
    if temperature != 0.0 {
        // Lower colour temperatures look warmer.
        let kelvin = 6500.0 - 3000.0 * f64::from(temperature);
        let _ = write!(chain, ",colortemperature=temperature={kelvin:.3}:pl=1");
    }
    if tint > 0.0 {
        // Toward magenta: less green.
        let _ = write!(chain, ",colorchannelmixer=gg={:.6}", 1.0 - 0.25 * tint);
    } else if tint < 0.0 {
        // Toward green: less red and blue.
        let keep = 1.0 + 0.25 * tint;
        let _ = write!(chain, ",colorchannelmixer=rr={keep:.6}:bb={keep:.6}");
    }
}

/// `colorbalance` with each wheel's red, green and blue offsets for its
/// range; nothing when every wheel is neutral. A wheel's three offsets sum
/// to zero, so overall brightness stays close. The filter's own
/// preserve-lightness option is not used: it pushes strong settings the
/// wrong way (toward yellow for a blue push).
fn color_wheels(chain: &mut String, wheels: [ColorWheel; 3]) {
    let offsets = wheels.map(ColorWheel::offsets);
    if offsets.iter().flatten().all(|offset| *offset == 0.0) {
        return;
    }
    let options: Vec<String> = ["s", "m", "h"]
        .into_iter()
        .zip(offsets)
        .map(|(range, [red, green, blue])| {
            format!("r{range}={red:.6}:g{range}={green:.6}:b{range}={blue:.6}")
        })
        .collect();
    let _ = write!(chain, ",colorbalance={}", options.join(":"));
}

/// `curves` with every curve that is not straight; nothing when all are.
/// The points need no quoting: they hold no `:`, `,`, `;` or brackets.
fn tone_curves(chain: &mut String, curves: [ToneCurve; 4]) {
    let mut options = Vec::new();
    for (name, curve) in ["master", "red", "green", "blue"].into_iter().zip(curves) {
        if curve == IDENTITY_CURVE {
            continue;
        }
        let points: Vec<String> = CURVE_INPUTS
            .iter()
            .zip(curve)
            .map(|(input, output)| format!("{input}/{output:.6}"))
            .collect();
        options.push(format!("{name}={}", points.join(" ")));
    }
    if !options.is_empty() {
        let _ = write!(chain, ",curves={}", options.join(":"));
    }
}

#[cfg(test)]
mod tests {
    use super::ffmpeg_effect_filters;
    use prism_project::{VIDEO_EFFECTS, VideoEffect, VideoEffectKind};

    #[test]
    fn effects_compile_in_stack_order_and_skip_neutral_or_bypassed_ones() {
        assert_eq!(ffmpeg_effect_filters(&[], 1.0), "");
        // Neutral wheels and straight curves add nothing.
        assert_eq!(
            ffmpeg_effect_filters(
                &[
                    VideoEffect::new(VIDEO_EFFECTS[5]),
                    VideoEffect::new(VIDEO_EFFECTS[6])
                ],
                1.0
            ),
            ""
        );
        let neutral: Vec<VideoEffect> = VIDEO_EFFECTS
            .iter()
            .filter(|kind| {
                !matches!(
                    kind,
                    VideoEffectKind::BlackAndWhite
                        | VideoEffectKind::ColorWheels { .. }
                        | VideoEffectKind::Curves { .. }
                )
            })
            .map(|kind| VideoEffect::new(kind.reset()))
            .collect();
        // Defaults: neutral colour, blur radius 10, sharpen 1, vignette 0.5.
        assert_eq!(
            ffmpeg_effect_filters(&neutral, 1.0),
            ",gblur=sigma=5.000000,unsharp=5:5:1.000000:5:5:0,vignette=angle=0.785398"
        );
        let stack = [
            VideoEffect::new(VideoEffectKind::BlackAndWhite),
            VideoEffect {
                enabled: false,
                kind: VideoEffectKind::Sharpen { amount: 2.0 },
            },
            VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 8.0 }),
            VideoEffect::new(VideoEffectKind::BasicColor {
                exposure: 0.5,
                contrast: 0.25,
                saturation: -1.0,
                temperature: 1.0,
                tint: -0.5,
            }),
        ];
        assert_eq!(
            ffmpeg_effect_filters(&stack, 0.5),
            ",hue=s=0,gblur=sigma=2.000000,exposure=exposure=0.500000,eq=contrast=1.250000:saturation=0.000000,colortemperature=temperature=3500.000:pl=1,colorchannelmixer=rr=0.875000:bb=0.875000"
        );
    }

    #[test]
    fn wheels_and_curves_compile_to_colorbalance_and_curves() {
        use prism_project::{ColorWheel, IDENTITY_CURVE};
        let wheels = VideoEffectKind::ColorWheels {
            wheels: [
                ColorWheel {
                    hue: 240.0,
                    amount: 0.5,
                },
                ColorWheel::NEUTRAL,
                ColorWheel {
                    hue: 0.0,
                    amount: 0.2,
                },
            ],
        };
        assert_eq!(
            ffmpeg_effect_filters(&[VideoEffect::new(wheels)], 1.0),
            ",colorbalance=rs=-0.250000:gs=-0.250000:bs=0.500000:rm=0.000000:gm=0.000000:bm=0.000000:rh=0.200000:gh=-0.100000:bh=-0.100000"
        );
        let curves = VideoEffectKind::Curves {
            curves: [
                [0.0, 0.2, 0.5, 0.8, 1.0],
                IDENTITY_CURVE,
                IDENTITY_CURVE,
                [0.1, 0.25, 0.5, 0.75, 1.0],
            ],
        };
        assert_eq!(
            ffmpeg_effect_filters(&[VideoEffect::new(curves)], 1.0),
            ",curves=master=0/0.000000 0.25/0.200000 0.5/0.500000 0.75/0.800000 1/1.000000:blue=0/0.100000 0.25/0.250000 0.5/0.500000 0.75/0.750000 1/1.000000"
        );
    }
}

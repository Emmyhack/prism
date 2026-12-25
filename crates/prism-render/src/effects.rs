//! Video effects as `FFmpeg` filters (`docs/QUESTIONS.md`, "Video effects").
//! Export, the paused Program preview and playback all use this compiler,
//! so they agree.

use crate::mask_refine::mask_or_stylize;
use prism_core::LutId;
use prism_project::{
    CURVE_INPUTS, ColorWheel, IDENTITY_CURVE, ToneCurve, VideoEffect, VideoEffectKind,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// Whether a .cube file declares a one-dimensional or three-dimensional table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CubeLutKind {
    /// Per-channel lookup table.
    OneDimensional,
    /// RGB color cube.
    ThreeDimensional,
}

/// Reads the table type from a .cube header. The scan is bounded so preview
/// compilation never reads the full lookup table.
///
/// # Errors
///
/// Returns an error if the file cannot be read or the header is unrecognized.
pub fn cube_lut_kind(path: &Path) -> std::io::Result<CubeLutKind> {
    let file = std::fs::File::open(path)?;
    let mut lines = BufReader::new(file.take(64 * 1024)).lines();
    let mut kind = None;
    while let Some(line) = lines.next().transpose()? {
        match line.split_whitespace().next() {
            Some("LUT_1D_SIZE") => kind = Some(CubeLutKind::OneDimensional),
            Some("LUT_3D_SIZE") => return Ok(CubeLutKind::ThreeDimensional),
            Some(token) if token.parse::<f32>().is_ok() => break,
            _ => {}
        }
    }
    kind.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "expected a LUT_1D_SIZE or LUT_3D_SIZE header",
        )
    })
}

fn lut_filter(chain: &mut String, path: &str) {
    let file = Path::new(path);
    let one_dimensional = file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cube"))
        && matches!(cube_lut_kind(file), Ok(CubeLutKind::OneDimensional));
    let (filter, interpolation) = if one_dimensional {
        ("lut1d", "linear")
    } else {
        ("lut3d", "tetrahedral")
    };
    let _ = write!(
        chain,
        ",{filter}=file={}:interp={interpolation}",
        filter_path(path)
    );
}

/// A LUT at `intensity`: none at 0, the LUT alone at 1 (as before
/// intensity existed), and in between a graph branch that blends the LUT's
/// result over the untouched picture with that opacity. `labels` prefixes
/// the branch's link names.
fn lut_with_intensity(chain: &mut String, path: &str, intensity: f32, labels: &str) {
    if intensity <= 0.0 {
        return;
    }
    if intensity >= 1.0 {
        lut_filter(chain, path);
        return;
    }
    let mut lut = String::new();
    lut_filter(&mut lut, path);
    let _ = write!(
        chain,
        ",format=gbrp,split[{labels}a][{labels}b];[{labels}b]{}[{labels}l];\
         [{labels}l][{labels}a]blend=all_mode=normal:all_opacity={intensity:.6}",
        lut.trim_start_matches(',')
    );
}

/// `path` escaped for a filter option inside a filter graph: first as an
/// option value (`\`, `'`, `:`), then as graph text (`\`, `'`, `[`, `]`,
/// `,`, `;`).
#[must_use]
pub(crate) fn filter_path(path: &str) -> String {
    let escape = |text: &str, special: &[char]| {
        let mut escaped = String::with_capacity(text.len());
        for character in text.chars() {
            if special.contains(&character) {
                escaped.push('\\');
            }
            escaped.push(character);
        }
        escaped
    };
    escape(
        &escape(path, &['\\', '\'', ':']),
        &['\\', '\'', '[', ']', ',', ';'],
    )
}

/// Compiles a clip's enabled effects, in stack order, into filters to append
/// to a chain: empty when nothing applies, otherwise starting with a comma.
///
/// `pixel_scale` is the output height over the sequence frame height, so a
/// blur keeps its look in a smaller preview (1 for export). `luts` are the
/// project's LUT files; a LUT effect whose file is not listed adds nothing.
/// `scope` names the graph links a branching effect (the shaped vignette)
/// needs; it must be unique among the chains in one filter graph and
/// contain only letters, digits and `_`.
#[must_use]
pub fn ffmpeg_effect_filters(
    effects: &[VideoEffect],
    pixel_scale: f64,
    luts: &BTreeMap<LutId, String>,
    scope: &str,
) -> String {
    compile_effects(effects, pixel_scale, scope, |id| {
        luts.get(&id).map(String::as_str)
    })
}

/// Compiles preview effects, bypassing LUTs whose files are offline.
#[must_use]
pub fn ffmpeg_preview_effect_filters(
    effects: &[VideoEffect],
    pixel_scale: f64,
    luts: &BTreeMap<LutId, String>,
    scope: &str,
) -> String {
    compile_effects(effects, pixel_scale, scope, |id| {
        luts.get(&id)
            .map(String::as_str)
            .filter(|path| std::path::Path::new(path).is_file())
    })
}

/// Where the trailing run of colour-only effects in `effects` starts: the
/// effects that map each colour to another the same way wherever it is
/// (Curves, Tone, Color Wheels, and Basic Color using only temperature and
/// tint), whose filters run in RGB whatever the source. `FFmpeg` can run
/// that run once over every colour to make a table a GPU looks colours up
/// in (`prism-gpu`, `docs/QUESTIONS.md`, "GPU rendering (#509)"); the
/// effects before it are still applied by `FFmpeg` to the picture. Returns
/// `effects.len()` when the stack ends with any other effect.
#[must_use]
pub fn colour_table_start(effects: &[VideoEffect]) -> usize {
    let mut start = effects.len();
    for (index, effect) in effects.iter().enumerate().rev() {
        if !effect.enabled {
            start = index;
            continue;
        }
        // A mask just before it limits it to an area.
        let limited = effects[..index]
            .iter()
            .rev()
            .find(|before| before.enabled)
            .is_some_and(|before| before.limits_next && before.kind.can_limit_next());
        if limited || !colour_only(&effect.kind) {
            break;
        }
        start = index;
    }
    start
}

/// Whether `kind` only maps each colour to another, in RGB.
fn colour_only(kind: &VideoEffectKind) -> bool {
    match kind {
        VideoEffectKind::Curves { .. }
        | VideoEffectKind::Tone { .. }
        | VideoEffectKind::ColorWheels { .. } => true,
        VideoEffectKind::BasicColor {
            exposure,
            contrast,
            saturation,
            ..
        } => *exposure == 0.0 && *contrast == 0.0 && *saturation == 0.0,
        _ => false,
    }
}

fn compile_effects<'a>(
    effects: &[VideoEffect],
    pixel_scale: f64,
    scope: &str,
    lut_path: impl Fn(LutId) -> Option<&'a str>,
) -> String {
    let mut chain = String::new();
    // Masks waiting to limit the next effect (`effect_scope`).
    let mut limits = Vec::new();
    for (position, effect) in effects
        .iter()
        .enumerate()
        .filter(|(_, effect)| effect.enabled)
    {
        if effect.limits_next && effect.kind.can_limit_next() {
            limits.push(effect.kind);
            continue;
        }
        if limits.is_empty() {
            effect_filter(&mut chain, position, effect, pixel_scale, scope, &lut_path);
            continue;
        }
        let mut limited = String::new();
        effect_filter(
            &mut limited,
            position,
            effect,
            pixel_scale,
            scope,
            &lut_path,
        );
        crate::effect_scope::limited(
            &mut chain,
            &format!("{scope}_s{position}"),
            &limits,
            &limited,
        );
        limits.clear();
    }
    // Masks limiting nothing (the last in the stack) change nothing.
    chain
}

/// Appends one enabled effect's filters to `chain`.
#[allow(clippy::too_many_lines)]
fn effect_filter<'a>(
    chain: &mut String,
    position: usize,
    effect: &VideoEffect,
    pixel_scale: f64,
    scope: &str,
    lut_path: &impl Fn(LutId) -> Option<&'a str>,
) {
    match effect.kind {
        VideoEffectKind::AntiFlicker { amount } => {
            // Vertical only: a near-zero horizontal sigma.
            let sigma = f64::from(amount) * pixel_scale;
            if sigma > 0.0 {
                let _ = write!(chain, ",gblur=sigma=0.01:sigmaV={sigma:.6}");
            }
        }
        VideoEffectKind::ColourMatch { gain, offset } => colour_match(chain, gain, offset),
        VideoEffectKind::Mask { .. } => mask(
            chain,
            &format!("{scope}_m{position}"),
            &effect.kind.values(),
        ),
        VideoEffectKind::PathMask { .. } => {
            crate::path_mask::path_mask_effect(
                chain,
                &format!("{scope}_p{position}"),
                &effect.kind,
            );
        }
        VideoEffectKind::HslSecondary {
            key,
            hue,
            saturation,
            brightness,
        } => hsl_secondary(
            chain,
            &format!("{scope}_k{position}"),
            key,
            [hue, saturation, brightness],
        ),
        VideoEffectKind::HueSaturation { ranges } => hue_saturation(chain, ranges),
        VideoEffectKind::ShapedVignette {
            amount,
            midpoint,
            roundness,
            feather,
        } => shaped_vignette(
            chain,
            &format!("{scope}_v{position}"),
            [amount, midpoint, roundness, feather],
        ),
        VideoEffectKind::Tone {
            highlights,
            shadows,
            whites,
            blacks,
        } => tone(chain, highlights, shadows, whites, blacks),
        VideoEffectKind::BasicColor {
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
        } => basic_color(chain, exposure, contrast, saturation, temperature, tint),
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
        VideoEffectKind::ColorWheels { wheels } => color_wheels(chain, wheels),
        VideoEffectKind::Curves { curves } => tone_curves(chain, curves),
        VideoEffectKind::Lut { lut, intensity } => {
            if let Some(path) = lut_path(lut) {
                lut_with_intensity(chain, path, intensity, &format!("{scope}_l{position}"));
            }
        }
        // The library's effects.
        _ => mask_or_stylize(chain, &effect.kind, pixel_scale, (scope, position)),
    }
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
        chain.push_str(&crate::lgpl_filters::eq_lut(
            f64::from(1.0 + contrast),
            0.0,
            f64::from(1.0 + saturation),
        ));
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

/// The shaped vignette as a graph branch: a small brightness mask is drawn
/// with `geq` at 160 pixels wide (keeping the frame's aspect), scaled to the
/// frame, and multiplied in. Drawing the mask small keeps it fast (`geq` at
/// full size is far too slow for playback). `labels` prefixes the branch's
/// link names. Nothing is added when `amount` is 0.
fn shaped_vignette(
    chain: &mut String,
    labels: &str,
    [amount, midpoint, roundness, feather]: [f32; 4],
) {
    if amount <= 0.0 {
        return;
    }
    // Distance from the centre, 0 at the centre: in units of the frame's
    // half-width and half-height (an ellipse) blended towards units of the
    // half-diagonal (a circle) by roundness.
    let axis = |position: &str, size: &str| {
        format!(
            "({position}-{size}/2)/({size}/2)*{ellipse:.6}+({position}-{size}/2)/(hypot(W,H)/2)*{roundness:.6}",
            ellipse = 1.0 - roundness,
        )
    };
    let distance = format!("hypot({},{})", axis("X", "W"), axis("Y", "H"));
    let width = feather.max(0.01);
    let mask = format!(
        "255*(1-{amount:.6}*(0.5-0.5*cos(PI*clip(({distance}-{midpoint:.6})/{width:.6},0,1))))"
    );
    let _ = write!(
        chain,
        ",format=gbrp,split=3[{labels}a][{labels}b][{labels}r];\
         [{labels}b]scale=160:-2,format=gray,geq=lum={},format=gbrp[{labels}m];\
         [{labels}m][{labels}r]scale=rw:rh[{labels}s];\
         [{labels}a][{labels}s]blend=all_mode=multiply",
        filter_path(&mask)
    );
}

/// Colour Match: `out = gain × in + offset` per channel with `lutrgb`
/// (offsets are fractions of full scale); nothing when neutral.
/// Width the mask is drawn at before it is scaled to the picture: large
/// enough for a crisp edge, small enough for `geq` to keep up with playback.
const MASK_WIDTH: u32 = 480;

/// The mask as a graph branch: a coverage image is drawn with `geq` at
/// [`MASK_WIDTH`] pixels wide (keeping the picture's aspect), scaled to the
/// picture and multiplied into its alpha, so whatever is beneath shows where
/// the mask is clear. The shape is a superellipse: roundness 1 is an
/// ellipse, 0 is close to a rectangle. `values` are the effect's settings in
/// `values()` order; `labels` prefixes the branch's links.
pub(crate) fn mask(chain: &mut String, labels: &str, values: &[f32]) {
    let &[
        center_x,
        center_y,
        width,
        height,
        roundness,
        feather,
        invert,
    ] = values
    else {
        return;
    };
    let exponent = 2.0 + (1.0 - roundness.clamp(0.0, 1.0)) * 30.0;
    let half_width = (width / 2.0).max(1e-4);
    let half_height = (height / 2.0).max(1e-4);
    let soft = feather.clamp(0.0, 1.0).max(0.001);
    let distance = format!(
        "pow(pow(abs(X/W-{center_x:.6})/{half_width:.6},{exponent:.6})+\
         pow(abs(Y/H-{center_y:.6})/{half_height:.6},{exponent:.6}),1/{exponent:.6})"
    );
    let inside = format!(
        "(0.5+0.5*cos(PI*clip(({distance}-{edge:.6})/{soft:.6},0,1)))",
        edge = 1.0 - soft
    );
    let coverage = format!(
        "255*({inside}*{keep:.6}+(1-{inside})*{invert:.6})",
        keep = 1.0 - invert,
    );
    let _ = write!(
        chain,
        ",format=rgba,split=4[{labels}a][{labels}b][{labels}r][{labels}c];\
         [{labels}b]scale={MASK_WIDTH}:-2,format=gray,geq=lum={}[{labels}m];\
         [{labels}m][{labels}r]scale=rw:rh[{labels}s];\
         [{labels}a]alphaextract[{labels}k];\
         [{labels}k][{labels}s]blend=all_mode=multiply[{labels}n];\
         [{labels}c][{labels}n]alphamerge",
        filter_path(&coverage)
    );
}

fn colour_match(chain: &mut String, gain: [f32; 3], offset: [f32; 3]) {
    let neutral = gain.iter().all(|value| (value - 1.0).abs() < 1e-6)
        && offset.iter().all(|value| value.abs() < 1e-6);
    if neutral {
        return;
    }
    let channels: Vec<String> = ["r", "g", "b"]
        .into_iter()
        .zip(gain.into_iter().zip(offset))
        .map(|(channel, (gain, offset))| format!("{channel}=clipval*{gain:.6}{offset:+.6}*maxval"))
        .collect();
    let _ = write!(chain, ",lutrgb={}", channels.join(":"));
}

/// HSL Secondary as a graph branch: one copy of the picture is corrected
/// (`hue` shift and saturation, `eq` brightness); `colorkey` makes the key
/// colour transparent in the other copy, which is laid over the corrected
/// one, so the correction shows only where the key matched. Nothing is
/// added when the correction is neutral.
fn hsl_secondary(
    chain: &mut String,
    labels: &str,
    key: prism_project::SecondaryKey,
    [hue, saturation, brightness]: [f32; 3],
) {
    if hue == 0.0 && saturation == 0.0 && brightness == 0.0 {
        return;
    }
    let [red, green, blue] = key.rgb();
    let _ = write!(
        chain,
        ",format=gbrp,split[{labels}a][{labels}b];\
         [{labels}b]hue=h={hue:.6}:s={:.6}{}[{labels}c];\
         [{labels}a]format=rgba,colorkey=color=0x{red:02x}{green:02x}{blue:02x}:similarity={:.6}:blend={:.6}[{labels}k];\
         [{labels}c][{labels}k]overlay=format=auto",
        1.0 + saturation,
        crate::lgpl_filters::eq_lut(1.0, f64::from(0.25 * brightness), 1.0),
        key.range,
        key.softness,
    );
}

/// One `huesaturation` per colour range that changes anything (reds,
/// yellows, greens, cyans, blues, magentas); the filter's own falloff
/// decides how far a range reaches into its neighbours.
fn hue_saturation(chain: &mut String, ranges: [prism_project::HueRange; 6]) {
    for (letter, range) in ["r", "y", "g", "c", "b", "m"].into_iter().zip(ranges) {
        if range == prism_project::HueRange::NEUTRAL {
            continue;
        }
        let _ = write!(
            chain,
            ",huesaturation=colors={letter}:hue={:.6}:saturation={:.6}:intensity={:.6}",
            range.hue, range.saturation, range.luminance
        );
    }
}

/// How far a full Tone setting moves a black, white, shadow or highlight
/// point, as a fraction of full scale.
const TONE_RANGE: f32 = 0.15;

/// Tone: whites and blacks set `colorlevels` black and white points
/// (negative blacks crush by raising the input black point, positive ones
/// lift the output black point; positive whites brighten by lowering the
/// input white point, negative ones dim the output white point), then
/// shadows and highlights move the 25% and 75% points of a master curve.
fn tone(chain: &mut String, highlights: f32, shadows: f32, whites: f32, blacks: f32) {
    let mut levels = Vec::new();
    if blacks < 0.0 {
        levels.push(("imin", -TONE_RANGE * blacks));
    } else if blacks > 0.0 {
        levels.push(("omin", TONE_RANGE * blacks));
    }
    if whites > 0.0 {
        levels.push(("imax", 1.0 - TONE_RANGE * whites));
    } else if whites < 0.0 {
        levels.push(("omax", 1.0 + TONE_RANGE * whites));
    }
    if !levels.is_empty() {
        let options: Vec<String> = levels
            .iter()
            .flat_map(|(point, value)| {
                ["r", "g", "b"].map(|channel| format!("{channel}{point}={value:.6}"))
            })
            .collect();
        let _ = write!(chain, ",colorlevels={}", options.join(":"));
    }
    if shadows != 0.0 || highlights != 0.0 {
        let _ = write!(
            chain,
            ",curves=master=0/0 0.25/{:.6} 0.75/{:.6} 1/1",
            0.25 + TONE_RANGE * shadows,
            0.75 + TONE_RANGE * highlights
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{ffmpeg_effect_filters, ffmpeg_preview_effect_filters, filter_path};
    use prism_project::{VIDEO_EFFECTS, VideoEffect, VideoEffectKind};
    use std::collections::BTreeMap;

    #[test]
    fn only_a_trailing_run_of_unlimited_colour_effects_goes_to_a_colour_table() {
        use super::colour_table_start;
        let curves = VideoEffect::new(VideoEffectKind::Curves {
            curves: [prism_project::IDENTITY_CURVE; 4],
        });
        let warm = VideoEffect::new(VideoEffectKind::BasicColor {
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.4,
            tint: -0.2,
        });
        let brighter = VideoEffect::new(VideoEffectKind::BasicColor {
            exposure: 0.5,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
        });
        let blur = VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 4.0 });
        assert_eq!(colour_table_start(&[]), 0);
        assert_eq!(colour_table_start(&[blur, curves, warm]), 1);
        // Exposure runs in floating point from the source, so it stays.
        assert_eq!(colour_table_start(&[curves, brighter]), 2);
        assert_eq!(colour_table_start(&[curves, blur]), 2);
        // A bypassed effect changes nothing wherever it is.
        let mut bypassed = blur;
        bypassed.enabled = false;
        assert_eq!(colour_table_start(&[blur, curves, bypassed]), 1);
        // An effect a mask limits stays with its mask.
        let mut mask = VideoEffect::new(VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.5,
            roundness: 1.0,
            feather: 0.0,
            invert: 0.0,
        });
        mask.limits_next = true;
        assert_eq!(colour_table_start(&[mask, curves, warm]), 2);
    }

    #[test]
    fn effects_compile_in_stack_order_and_skip_neutral_or_bypassed_ones() {
        assert_eq!(ffmpeg_effect_filters(&[], 1.0, &BTreeMap::new(), "fx"), "");
        // Neutral wheels and straight curves add nothing.
        assert_eq!(
            ffmpeg_effect_filters(
                &[
                    VideoEffect::new(VIDEO_EFFECTS[5]),
                    VideoEffect::new(VIDEO_EFFECTS[6])
                ],
                1.0,
                &BTreeMap::new(),
                "fx"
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
                        | VideoEffectKind::ShapedVignette { .. }
                        | VideoEffectKind::AntiFlicker { .. }
                        | VideoEffectKind::Mask { .. }
                        | VideoEffectKind::PathMask { .. }
                        | VideoEffectKind::RefineEdge { .. }
                        | VideoEffectKind::LumaMask { .. }
                        | VideoEffectKind::ColourMask { .. }
                        | VideoEffectKind::ChromaKey { .. }
                ) && !crate::stylize::stylize(&mut String::new(), kind, 1.0, "probe")
            })
            .map(|kind| VideoEffect::new(kind.reset()))
            .collect();
        // Defaults: neutral colour, blur radius 10, sharpen 1, vignette 0.5.
        assert_eq!(
            ffmpeg_effect_filters(&neutral, 1.0, &BTreeMap::new(), "fx"),
            ",gblur=sigma=5.000000,unsharp=5:5:1.000000:5:5:0,vignette=angle=0.785398"
        );
        let stack = [
            VideoEffect::new(VideoEffectKind::BlackAndWhite),
            VideoEffect {
                enabled: false,
                kind: VideoEffectKind::Sharpen { amount: 2.0 },
                limits_next: false,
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
            ffmpeg_effect_filters(&stack, 0.5, &BTreeMap::new(), "fx"),
            ",hue=s=0,gblur=sigma=2.000000,exposure=exposure=0.500000,lutyuv=y=clip(floor(val*5120/4096)+-33\\,0\\,255):u=clip(floor(val*0/4096)+127\\,0\\,255):v=clip(floor(val*0/4096)+127\\,0\\,255),colortemperature=temperature=3500.000:pl=1,colorchannelmixer=rr=0.875000:bb=0.875000"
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
                    lightness: 0.0,
                },
                ColorWheel::NEUTRAL,
                ColorWheel {
                    hue: 0.0,
                    amount: 0.2,
                    lightness: 0.0,
                },
            ],
        };
        assert_eq!(
            ffmpeg_effect_filters(&[VideoEffect::new(wheels)], 1.0, &BTreeMap::new(), "fx"),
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
            ffmpeg_effect_filters(&[VideoEffect::new(curves)], 1.0, &BTreeMap::new(), "fx"),
            ",curves=master=0/0.000000 0.25/0.200000 0.5/0.500000 0.75/0.800000 1/1.000000:blue=0/0.100000 0.25/0.250000 0.5/0.500000 0.75/0.750000 1/1.000000"
        );
    }

    #[test]
    fn a_lut_compiles_with_its_path_escaped_and_an_unlisted_one_adds_nothing() {
        let lut = prism_core::LutId::new();
        let effect = [VideoEffect::new(VideoEffectKind::Lut {
            lut,
            intensity: 1.0,
        })];
        assert_eq!(
            ffmpeg_effect_filters(&effect, 1.0, &BTreeMap::new(), "fx"),
            ""
        );
        let luts = BTreeMap::from([(lut, "/looks/it's [odd], a;b:c.cube".to_owned())]);
        assert_eq!(
            ffmpeg_effect_filters(&effect, 1.0, &luts, "fx"),
            r",lut3d=file=/looks/it\\\'s \[odd\]\, a\;b\\:c.cube:interp=tetrahedral"
        );
        assert_eq!(ffmpeg_preview_effect_filters(&effect, 1.0, &luts, "fx"), "");
        assert_eq!(filter_path("plain/path.cube"), "plain/path.cube");
    }

    #[test]
    fn tone_moves_black_and_white_points_and_the_shadow_and_highlight_points() {
        use prism_project::VideoEffectKind;
        let compile = |highlights, shadows, whites, blacks| {
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::Tone {
                    highlights,
                    shadows,
                    whites,
                    blacks,
                })],
                1.0,
                &BTreeMap::new(),
                "fx",
            )
        };
        assert_eq!(compile(0.0, 0.0, 0.0, 0.0), "", "neutral adds nothing");
        assert_eq!(
            compile(0.0, 0.0, 1.0, -1.0),
            ",colorlevels=rimin=0.150000:gimin=0.150000:bimin=0.150000:rimax=0.850000:gimax=0.850000:bimax=0.850000"
        );
        assert_eq!(
            compile(-0.5, 1.0, -1.0, 1.0),
            ",colorlevels=romin=0.150000:gomin=0.150000:bomin=0.150000:romax=0.850000:gomax=0.850000:bomax=0.850000,curves=master=0/0 0.25/0.400000 0.75/0.675000 1/1"
        );
    }

    #[test]
    fn the_shaped_vignette_is_a_scoped_branch_with_a_small_mask() {
        use prism_project::VideoEffectKind;
        let vignette = |amount| {
            VideoEffect::new(VideoEffectKind::ShapedVignette {
                amount,
                midpoint: 0.5,
                roundness: 1.0,
                feather: 0.3,
            })
        };
        assert_eq!(
            ffmpeg_effect_filters(&[vignette(0.0)], 1.0, &BTreeMap::new(), "v0_1"),
            ""
        );
        let chain = ffmpeg_effect_filters(
            &[vignette(0.8), vignette(0.4)],
            1.0,
            &BTreeMap::new(),
            "v0_1",
        );
        assert!(
            chain.starts_with(",format=gbrp,split=3[v0_1_v0a][v0_1_v0b][v0_1_v0r];"),
            "{chain}"
        );
        assert!(
            chain.contains("[v0_1_v0b]scale=160:-2,format=gray,geq=lum="),
            "{chain}"
        );
        assert!(
            chain.contains("[v0_1_v0a][v0_1_v0s]blend=all_mode=multiply"),
            "{chain}"
        );
        assert!(
            chain.contains("split=3[v0_1_v1a]"),
            "the second gets its own links: {chain}"
        );
        // Commas in the mask expression are escaped for the graph.
        assert!(chain.contains("cos(PI*clip("), "{chain}");
        assert!(chain.contains("\\,0\\,1"), "{chain}");
    }

    #[test]
    fn lut_intensity_is_none_whole_or_a_blended_branch() {
        use prism_project::VideoEffectKind;
        let lut = prism_core::LutId::new();
        let luts = BTreeMap::from([(lut, "/looks/film.3dl".to_owned())]);
        let at = |intensity| {
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::Lut { lut, intensity })],
                1.0,
                &luts,
                "v1_0",
            )
        };
        assert_eq!(at(0.0), "");
        assert_eq!(
            at(1.0),
            ",lut3d=file=/looks/film.3dl:interp=tetrahedral",
            "as before intensity"
        );
        assert_eq!(
            at(0.25),
            ",format=gbrp,split[v1_0_l0a][v1_0_l0b];[v1_0_l0b]lut3d=file=/looks/film.3dl:interp=tetrahedral[v1_0_l0l];[v1_0_l0l][v1_0_l0a]blend=all_mode=normal:all_opacity=0.250000"
        );
    }

    #[test]
    fn hue_saturation_adjusts_only_the_changed_ranges() {
        use prism_project::{HueRange, VideoEffectKind};
        let mut ranges = [HueRange::NEUTRAL; 6];
        assert_eq!(
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::HueSaturation { ranges })],
                1.0,
                &BTreeMap::new(),
                "fx"
            ),
            ""
        );
        ranges[0].saturation = -1.0;
        ranges[4] = HueRange {
            hue: 30.0,
            saturation: 0.0,
            luminance: 0.25,
        };
        assert_eq!(
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::HueSaturation { ranges })],
                1.0,
                &BTreeMap::new(),
                "fx"
            ),
            ",huesaturation=colors=r:hue=0.000000:saturation=-1.000000:intensity=0.000000,huesaturation=colors=b:hue=30.000000:saturation=0.000000:intensity=0.250000"
        );
    }

    #[test]
    fn hsl_secondary_corrects_under_a_keyed_copy() {
        use prism_project::{SecondaryKey, VideoEffectKind};
        let effect = |hue| {
            VideoEffect::new(VideoEffectKind::HslSecondary {
                key: SecondaryKey::DEFAULT,
                hue,
                saturation: 0.0,
                brightness: 0.0,
            })
        };
        assert_eq!(
            ffmpeg_effect_filters(&[effect(0.0)], 1.0, &BTreeMap::new(), "fx"),
            ""
        );
        assert_eq!(
            ffmpeg_effect_filters(&[effect(120.0)], 1.0, &BTreeMap::new(), "v0_2"),
            ",format=gbrp,split[v0_2_k0a][v0_2_k0b];[v0_2_k0b]hue=h=120.000000:s=1.000000[v0_2_k0c];[v0_2_k0a]format=rgba,colorkey=color=0xcc3333:similarity=0.200000:blend=0.100000[v0_2_k0k];[v0_2_k0c][v0_2_k0k]overlay=format=auto"
        );
        assert_eq!(SecondaryKey::DEFAULT.rgb(), [204, 51, 51]);
        let blue = SecondaryKey {
            hue: 240.0,
            saturation: 1.0,
            lightness: 0.5,
            ..SecondaryKey::DEFAULT
        };
        assert_eq!(blue.rgb(), [0, 0, 255]);
    }

    #[test]
    fn colour_match_scales_and_offsets_each_channel() {
        use prism_project::VideoEffectKind;
        let compile = |gain, offset| {
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::ColourMatch {
                    gain,
                    offset,
                })],
                1.0,
                &BTreeMap::new(),
                "fx",
            )
        };
        assert_eq!(compile([1.0; 3], [0.0; 3]), "");
        assert_eq!(
            compile([1.5, 1.0, 0.5], [0.1, 0.0, -0.05]),
            ",lutrgb=r=clipval*1.500000+0.100000*maxval:g=clipval*1.000000+0.000000*maxval:b=clipval*0.500000-0.050000*maxval"
        );
    }

    #[test]
    fn anti_flicker_blurs_vertically_and_scales_with_the_preview() {
        use prism_project::VideoEffectKind;
        let compile = |amount, scale| {
            ffmpeg_effect_filters(
                &[VideoEffect::new(VideoEffectKind::AntiFlicker { amount })],
                scale,
                &BTreeMap::new(),
                "fx",
            )
        };
        assert_eq!(compile(0.0, 1.0), "");
        assert_eq!(compile(0.5, 1.0), ",gblur=sigma=0.01:sigmaV=0.500000");
        assert_eq!(compile(0.5, 0.5), ",gblur=sigma=0.01:sigmaV=0.250000");
    }

    #[test]
    fn the_mask_multiplies_a_drawn_shape_into_alpha() {
        use prism_project::VideoEffectKind;
        let mask = VideoEffect::new(VideoEffectKind::Mask {
            center_x: 0.25,
            center_y: 0.5,
            width: 0.5,
            height: 1.0,
            roundness: 0.0,
            feather: 0.2,
            invert: 1.0,
        });
        let chain = ffmpeg_effect_filters(&[mask], 1.0, &BTreeMap::new(), "v1_0");
        assert!(
            chain.starts_with(",format=rgba,split=4[v1_0_m0a][v1_0_m0b][v1_0_m0r][v1_0_m0c];"),
            "{chain}"
        );
        assert!(
            chain.contains("[v1_0_m0b]scale=480:-2,format=gray,geq=lum="),
            "{chain}"
        );
        // A rectangle uses a high exponent; the centre and half sizes appear.
        assert!(
            chain.contains("abs(X/W-0.250000)/0.250000\\,32.000000"),
            "{chain}"
        );
        assert!(chain.contains("abs(Y/H-0.500000)/0.500000"), "{chain}");
        assert!(
            chain.contains("[v1_0_m0a]alphaextract[v1_0_m0k]"),
            "{chain}"
        );
        assert!(chain.ends_with("[v1_0_m0c][v1_0_m0n]alphamerge"), "{chain}");
    }
}

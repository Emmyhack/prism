//! LGPL stand-ins for the GPL-only `FFmpeg` filters `eq` and `perspective`
//! (`docs/QUESTIONS.md`, "LGPL filters (#539)"). Each one does the same
//! arithmetic as the filter it replaces, so the output is unchanged to the
//! bit:
//! - `lutyuv` table for `eq`: `eq`'s integer path for contrast, brightness
//!   and saturation, and its floating-point table for gamma.
//! - `geq` expression for `perspective`: the same perspective coefficients,
//!   positions rounded to 1/256 pixel, and the same bilinear sampling with
//!   edges clamped. The sampling positions are worked out once into a map.
//!   It is still much slower than `perspective` (about 0.4 s against 0.03 s
//!   for a 1080p frame), and only a corner-pinned layer pays for it.

use std::fmt::Write as _;

/// The filters `FFmpeg`'s `configure` builds only with `--enable-gpl`.
/// Prism's filter graphs use none of them (ADR-012).
pub const GPL_ONLY_FILTERS: [&str; 32] = [
    "blackframe",
    "boxblur",
    "boxblur_opencl",
    "colormatrix",
    "cover_rect",
    "cropdetect",
    "delogo",
    "eq",
    "find_rect",
    "fspp",
    "histeq",
    "hqdn3d",
    "interlace",
    "kerndeint",
    "mcdeint",
    "mpdecimate",
    "mptestsrc",
    "nnedi",
    "owdenoise",
    "perspective",
    "phase",
    "pp7",
    "pullup",
    "repeatfields",
    "sab",
    "signature",
    "smartblur",
    "spp",
    "stereo3d",
    "super2xsai",
    "tinterlace",
    "uspp",
];

/// The GPL-only filters `graph` names, in the order they appear.
#[must_use]
pub fn gpl_only_filters_in(graph: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    for (index, _) in graph.match_indices('=') {
        let before = &graph[..index];
        let start = before
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |at| at + 1);
        let name = &before[start..];
        // A filter name starts the graph or follows a separator or label.
        let after_separator = before[..start]
            .chars()
            .next_back()
            .is_none_or(|c| matches!(c, ',' | ';' | ']' | '"' | ' '));
        if let Some(filter) = GPL_ONLY_FILTERS
            .iter()
            .find(|filter| after_separator && **filter == name)
        {
            found.push(*filter);
        }
    }
    found
}

/// `eq=contrast=…:brightness=…:saturation=…` as a `lutyuv` table, with
/// each value given as `eq` would read it from `{:.6}` text. Empty when
/// `eq` would leave the picture as it is.
#[must_use]
pub fn eq_lut(contrast: f64, brightness: f64, saturation: f64) -> String {
    let luma = eq_plane(contrast, brightness);
    let chroma = eq_plane(saturation, 0.0);
    lutyuv(luma.as_deref(), chroma.as_deref())
}

/// `eq=gamma=…` as a `lutyuv` table; empty for a gamma of one.
#[must_use]
pub fn gamma_lut(gamma: f64) -> String {
    if (gamma - 1.0).abs() < f64::EPSILON {
        return String::new();
    }
    lutyuv(Some(&eq_gamma_table(1.0, 0.0, gamma)), None)
}

fn lutyuv(luma: Option<&str>, chroma: Option<&str>) -> String {
    let mut filter = String::new();
    for (plane, expression) in [("y", luma), ("u", chroma), ("v", chroma)] {
        if let Some(expression) = expression {
            let separator = if filter.is_empty() { ",lutyuv=" } else { ":" };
            let _ = write!(filter, "{separator}{plane}={expression}");
        }
    }
    filter
}

/// One plane of `eq` with gamma one: nothing when unchanged, otherwise its
/// 12-bit fixed-point contrast and brightness (`process_c`), or its table
/// for a contrast too large for that.
fn eq_plane(contrast: f64, brightness: f64) -> Option<String> {
    let (contrast, brightness) = (as_written(contrast), as_written(brightness));
    if contrast == 1.0 && brightness == 0.0 {
        return None;
    }
    if contrast.abs() >= 7.9 {
        return Some(eq_gamma_table(contrast, brightness, 1.0));
    }
    // The same integer steps as `eq`'s C code, which truncates toward zero.
    #[allow(clippy::cast_possible_truncation)]
    let scale = (contrast * 256.0 * 16.0) as i64;
    #[allow(clippy::cast_possible_truncation)]
    let offset = ((100.0 * brightness + 100.0) as i64) * 511 / 200 - 128 - scale / 32;
    Some(format!("clip(floor(val*{scale}/4096)+{offset}\\,0\\,255)"))
}

/// `eq`'s floating-point table (`create_lut`) for one plane.
fn eq_gamma_table(contrast: f64, brightness: f64, gamma: f64) -> String {
    let (contrast, brightness) = (as_written(contrast), as_written(brightness));
    let exponent = 1.0 / as_written(gamma);
    let level = format!("({contrast:?}*(val/255-0.5)+0.5+{brightness:?})");
    let curved = format!("pow({level}\\,{exponent:?})");
    format!("if(lte({level}\\,0)\\,0\\,if(gte({curved}\\,1)\\,255\\,trunc(256*{curved})))")
}

/// `value` as `FFmpeg` reads it back from the six decimals Prism writes.
fn as_written(value: f64) -> f64 {
    format!("{value:.6}").parse().unwrap_or(value)
}

/// `perspective`'s coefficients (sense=destination) into slots 0 to 8,
/// each worked out the same way, in the same order, from `W` and `H`.
fn perspective_coefficients(corners: [f32; 8]) -> String {
    let reference: Vec<[String; 2]> = corners
        .chunks(2)
        .map(|pair| [format!("(W*{:.6})", pair[0]), format!("(H*{:.6})", pair[1])])
        .collect();
    let r = |corner: usize, axis: usize| reference[corner][axis].as_str();
    // ref[a].x * (ref[b].y - ref[c].y), the shape of every term of t0-t3.
    let cross = |a, b, c| format!("{}*({}-{})", r(a, 0), r(b, 1), r(c, 1));
    let sum = |[a, b, c]: [(usize, usize, usize); 3]| {
        format!(
            "{}+{}+{}",
            cross(a.0, a.1, a.2),
            cross(b.0, b.1, b.2),
            cross(c.0, c.1, c.2)
        )
    };
    let t0 = sum([(0, 3, 1), (1, 0, 3), (3, 1, 0)]);
    let t1 = sum([(1, 2, 3), (2, 3, 1), (3, 1, 2)]);
    let t2 = sum([(0, 3, 2), (2, 0, 3), (3, 2, 0)]);
    let t3 = format!("({})", sum([(0, 1, 2), (1, 2, 0), (2, 0, 1)]));
    let across = |a, b| format!("({}-{})", r(a, 0), r(b, 0));
    let down = |a, b| format!("({}-{})", r(a, 1), r(b, 1));
    // ref[a].y * ref[b].x - ref[a].x * ref[b].y
    let det = |a, b| format!("({}*{}-{}*{})", r(a, 1), r(b, 0), r(a, 0), r(b, 1));
    // Only ten values can be stored: t0, t1 and t2 go in slots 9, 8 and 7
    // until the coefficients that need them are done, and t2 and t3 are
    // worked out again where a slot is gone.
    [
        format!("st(9,{t0});st(8,{t1});st(7,{t2})"),
        format!("st(0,ld(9)*ld(8)*W*{})", down(2, 0)),
        format!("st(1,ld(9)*ld(8)*W*{})", across(0, 2)),
        format!("st(2,ld(9)*ld(8)*W*{})", det(0, 2)),
        format!("st(3,ld(8)*ld(7)*H*{})", down(1, 0)),
        format!("st(4,ld(8)*ld(7)*H*{})", across(0, 1)),
        format!("st(5,ld(8)*ld(7)*H*{})", det(0, 1)),
        format!("st(6,ld(8)*ld(7)*{}+ld(9)*{t3}*{})", down(1, 0), down(2, 3)),
        format!(
            "st(7,ld(8)*ld(7)*{}+ld(9)*{t3}*{})",
            across(0, 1),
            across(3, 2)
        ),
        format!(
            "st(8,ld(8)*({t2})*{}+ld(9)*{t3}*({}*{}-{}*{}))",
            det(0, 1),
            r(2, 0),
            r(3, 1),
            r(2, 1),
            r(3, 0)
        ),
    ]
    .join(";")
}

/// `perspective=x0=W*…:y0=H*…:…:sense=destination:interpolation=linear`
/// on an RGBA picture, as `geq` filters. `corners` are the destination
/// corners (top left, top right, bottom left, bottom right) as fractions
/// of the width and height; `labels` prefixes the branch's links.
///
/// Where each pixel samples from is the same in every frame, so it is
/// worked out once, from the first frame, into a map picture for each
/// axis: the whole pixel in two bytes and the 1/256 fraction in a third.
/// `hstack` holds the maps beside every frame, and a second `geq` only
/// reads them and samples (#546).
#[must_use]
pub fn corner_pin_geq(corners: [f32; 8], labels: &str) -> String {
    // Worked out once per thread: a stored x8 of zero means not yet.
    let once = format!("if(eq(ld(8),0),{},0)", perspective_coefficients(corners));
    let denominator = "(ld(6)*X+ld(7)*Y+ld(8))";
    // One axis's position in 1/256 pixel, in slot 9. `lrint`: halves go to
    // the even neighbour. Outside the picture `perspective` takes the edge
    // pixel, so a position is clamped to it.
    let position = |numerator: &str, limit: &str| {
        format!(
            "{once};st(9,256*({numerator})/{denominator});\
             st(9,clip(if(eq(ld(9)-floor(ld(9)),0.5),floor(ld(9))+mod(floor(ld(9)),2),round(ld(9))),0,256*({limit}-1)))"
        )
    };
    let map = |numerator: &str, limit: &str| {
        let at = position(numerator, limit);
        format!(
            "format=gbrap,geq=r={}:g={}:b={}:a=0",
            escape(&format!("{at};mod(floor(ld(9)/256),256)")),
            escape(&format!("{at};floor(ld(9)/65536)")),
            escape(&format!("{at};mod(ld(9),256)")),
        )
    };
    // In the stacked picture the maps start a third and two thirds across.
    let read = |offset: &str| {
        let (x, y) = (format!("X+{offset}"), "Y");
        format!("r({x},{y})+256*g({x},{y})+b({x},{y})/256")
    };
    let (across, down) = (read("W/3"), read("2*W/3"));
    // `geq`'s own bilinear sampling, in doubles, is exact for 1/256
    // fractions, clamps at the edges as `perspective` does, and leaves the
    // rounding of its weighted sum to the expression.
    let plane = |sample: &str| {
        escape(&format!(
            "if(gte(X,W/3),0,floor({sample}({across},{down})+0.5))"
        ))
    };
    format!(
        ",format=gbrap,split[{labels}s][{labels}f];\
         [{labels}f]trim=end_frame=1,split[{labels}x][{labels}y];\
         [{labels}x]{}[{labels}u];\
         [{labels}y]{}[{labels}v];\
         [{labels}s][{labels}u][{labels}v]hstack=inputs=3,\
         geq=interpolation=bilinear:r={}:g={}:b={}:a={},crop=iw/3:ih:0:0,format=rgba",
        map("ld(0)*X+ld(1)*Y+ld(2)", "W"),
        map("ld(3)*X+ld(4)*Y+ld(5)", "H"),
        plane("r"),
        plane("g"),
        plane("b"),
        plane("alpha"),
    )
}

/// Escapes an expression for a filter option inside a filter graph.
fn escape(expression: &str) -> String {
    expression.replace(',', "\\,").replace(';', "\\;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_eq_settings_need_no_table() {
        assert_eq!(eq_lut(1.0, 0.0, 1.0), "");
        assert_eq!(gamma_lut(1.0), "");
        assert_eq!(
            eq_lut(1.0, 0.0, 0.5),
            ",lutyuv=u=clip(floor(val*2048/4096)+63\\,0\\,255):v=clip(floor(val*2048/4096)+63\\,0\\,255)"
        );
    }

    #[test]
    fn contrast_uses_eq_integer_steps() {
        // contrast 1.25: 5120/4096 and 255 - 128 - 160.
        assert_eq!(
            eq_lut(1.25, 0.0, 1.0),
            ",lutyuv=y=clip(floor(val*5120/4096)+-33\\,0\\,255)"
        );
    }

    #[test]
    fn gpl_only_filters_are_found_by_name_not_by_option() {
        assert_eq!(
            gpl_only_filters_in("[0:v]scale=1:1,eq=gamma=2[a];[a]perspective=x0=0"),
            ["eq", "perspective"]
        );
        assert!(gpl_only_filters_in("hue=s=0,lutyuv=y=val,colorchannelmixer=rr=1").is_empty());
        assert!(gpl_only_filters_in(&eq_lut(1.5, 0.2, 0.3)).is_empty());
        assert!(
            gpl_only_filters_in(&corner_pin_geq(
                [0.1, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                "v0_r1"
            ))
            .is_empty()
        );
    }
}

//! Transparency in `ProRes` 4444 exports (`docs/QUESTIONS.md`,
//! "Transparency in `ProRes` 4444 exports (#648)").
//!
//! The export graph is built opaque: a black base, clips padded with black
//! to the frame, and a final 4:2:0 picture. With transparency asked for,
//! [`make_transparent`] turns those into a clear base, clear padding and a
//! picture with alpha, and the encoder is given `yuva444p10le`. Gaps are
//! already clear layers.

use super::{ExportError, ExportFormat, ProResFlavour};
use std::ffi::OsString;

/// Why Render on GPU steps aside for a transparent export.
pub const GPU_DECLINED: &str = "transparency renders with FFmpeg";

/// Whether `format` can carry transparency.
#[must_use]
pub const fn supports_alpha(format: ExportFormat) -> bool {
    matches!(
        format,
        ExportFormat::ProRes(ProResFlavour::P4444 | ProResFlavour::P4444Xq)
    )
}

/// Refuses transparency for a format that cannot carry it.
///
/// # Errors
///
/// [`ExportError::AlphaUnsupported`] for any format but `ProRes` 4444 and
/// 4444 XQ.
pub(crate) fn check(format: ExportFormat, alpha: bool) -> Result<(), ExportError> {
    if alpha && !supports_alpha(format) {
        return Err(ExportError::AlphaUnsupported);
    }
    Ok(())
}

/// The export graph with a clear base and clear padding, ending in a
/// picture with alpha.
fn transparent_graph(filter: &str) -> String {
    let mut graph = filter.to_owned();
    // The base the tracks are laid over.
    if let Some(start) = graph.find("color=c=black:s=")
        && let Some(length) = graph[start..].find("[base];")
    {
        let end = start + length;
        let base = graph[start..end].replacen("color=c=black:", "color=c=black@0.0:", 1);
        graph.replace_range(start..end, &format!("{base},format=rgba"));
    }
    // Media of another shape: pad with clear bands, from a picture that
    // can hold them.
    graph = graph.replace(",pad=", ",format=rgba,pad=");
    graph = graph.replace(":color=black,", ":color=black@0.0,");
    graph.replace("format=yuv420p[outv]", "format=yuva444p10le[outv]")
}

/// Rewrites the `FFmpeg` arguments of an opaque export for transparency:
/// the graph after `-filter_complex`, and the encoder's pixel format.
pub(crate) fn make_transparent(arguments: &mut [OsString]) {
    let mut graph_next = false;
    for argument in arguments.iter_mut() {
        if graph_next {
            if let Some(graph) = argument.to_str() {
                *argument = OsString::from(transparent_graph(graph));
            }
            graph_next = false;
        } else if argument == "-filter_complex" {
            graph_next = true;
        } else if argument == "yuv444p10le" {
            *argument = OsString::from("yuva444p10le");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_becomes_clear_where_nothing_covers_it() {
        let graph = "[0:v:0]scale=640:360:force_original_aspect_ratio=decrease,pad=640:480:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=rgba[v0_0];\
color=c=black:s=640x480:r=25/1:d=1.000000[base];[base][vt0]overlay=shortest=1:format=auto[comp0];[comp0]format=yuv420p[outv]";
        let clear = transparent_graph(graph);
        assert!(
            clear.contains("color=c=black@0.0:s=640x480:r=25/1:d=1.000000,format=rgba[base];"),
            "{clear}"
        );
        assert!(
            clear.contains(",format=rgba,pad=640:480:(ow-iw)/2:(oh-ih)/2:color=black@0.0,setsar=1"),
            "{clear}"
        );
        assert!(clear.ends_with("format=yuva444p10le[outv]"), "{clear}");
        assert!(!clear.contains(":color=black,"), "{clear}");
    }

    #[test]
    fn only_prores_4444_carries_alpha() {
        assert!(supports_alpha(ExportFormat::ProRes(ProResFlavour::P4444)));
        assert!(supports_alpha(ExportFormat::ProRes(ProResFlavour::P4444Xq)));
        assert!(!supports_alpha(ExportFormat::ProRes(ProResFlavour::Hq)));
        assert!(!supports_alpha(ExportFormat::H264Mp4));
        assert!(check(ExportFormat::H264Mp4, true).is_err());
        assert!(check(ExportFormat::H264Mp4, false).is_ok());
    }

    #[test]
    fn the_encoder_is_given_alpha() {
        let mut arguments: Vec<OsString> = [
            "-filter_complex",
            "[x]format=yuv420p[outv]",
            "-pix_fmt",
            "yuv444p10le",
        ]
        .map(OsString::from)
        .to_vec();
        make_transparent(&mut arguments);
        assert_eq!(arguments[1], "[x]format=yuva444p10le[outv]");
        assert_eq!(arguments[3], "yuva444p10le");
    }
}

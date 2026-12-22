//! Captions on scripted and command-line exports (`docs/QUESTIONS.md`,
//! "Captions on scripted exports"): burn them in, write a caption file
//! beside the video (`srt` or `vtt`), and/or embed each caption track as a
//! subtitle stream; `tracks` limits the file and the streams to some tracks
//! (`docs/QUESTIONS.md`, "Caption tracks on export").

use super::CliError;
use prism_export::{CaptionExport, CaptionSidecar};
use serde::Deserialize;
use std::path::Path;

/// A recipe export's `captions` field.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RecipeCaptions {
    /// Draw the active caption track (and any shown with it) into the
    /// picture.
    #[serde(default)]
    pub burn_in: bool,
    /// Write a caption file per track beside the output: `"srt"` or `"vtt"`.
    #[serde(default)]
    pub file: Option<String>,
    /// Embed each caption track as a subtitle stream.
    #[serde(default)]
    pub embed: bool,
    /// The caption tracks, by index, that get a caption file and a subtitle
    /// stream; every track when left out.
    #[serde(default)]
    pub tracks: Option<Vec<usize>>,
}

/// The caption tracks `value` lists, such as `0,2`.
pub(super) fn caption_tracks(value: &str) -> Result<Vec<usize>, CliError> {
    value
        .split(',')
        .map(|index| {
            index.trim().parse().map_err(|_| {
                CliError::Command(format!(
                    "caption track {index:?} is not a track index such as 0 or 2"
                ))
            })
        })
        .collect()
}

/// Refuses an empty track list or one naming a track twice.
fn check_tracks(tracks: &[usize]) -> Result<(), CliError> {
    if tracks.is_empty() {
        return Err(CliError::Command(
            "caption tracks list no track; leave out file and embed instead".to_owned(),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    match tracks.iter().find(|&&index| !seen.insert(index)) {
        Some(index) => Err(CliError::Command(format!(
            "caption track {index} is listed twice"
        ))),
        None => Ok(()),
    }
}

/// The caption file format `value` names: `srt`, or `vtt` (`webvtt`).
pub(super) fn caption_file(value: &str) -> Result<CaptionSidecar, CliError> {
    match value.to_ascii_lowercase().as_str() {
        "srt" => Ok(CaptionSidecar::Srt),
        "vtt" | "webvtt" => Ok(CaptionSidecar::WebVtt),
        _ => Err(CliError::Command(format!(
            "unknown caption file {value:?}; use \"srt\" or \"vtt\""
        ))),
    }
}

impl RecipeCaptions {
    /// The export's caption options; the sequence's own caption style is
    /// used for burn-in.
    pub(super) fn options(&self) -> Result<CaptionExport, CliError> {
        let format = self.file.as_deref().map(caption_file).transpose()?;
        if let Some(tracks) = &self.tracks {
            check_tracks(tracks)?;
        }
        Ok(CaptionExport {
            burn_in: self.burn_in,
            sidecar: format.is_some(),
            sidecar_format: format.unwrap_or_default(),
            embed: self.embed,
            tracks: self.tracks.clone(),
            ..CaptionExport::default()
        })
    }

    /// The options for a recipe export to `output`. A caption file already
    /// beside `output` is refused here, before the recipe's transaction
    /// applies (the export checks every track's file again before it
    /// renders).
    pub(super) fn export(&self, output: &Path) -> Result<CaptionExport, CliError> {
        let options = self.options()?;
        let path = prism_export::sidecar_path(output, options.sidecar_format);
        if options.sidecar && path.exists() {
            return Err(CliError::Command(format!(
                "{} already exists; Prism does not replace files",
                path.display()
            )));
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::{RecipeCaptions, caption_file, caption_tracks};
    use prism_export::CaptionSidecar;
    use std::path::Path;

    fn parse(json: &str) -> Result<RecipeCaptions, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn caption_options_parse_and_unknown_ones_are_refused() -> Result<(), Box<dyn std::error::Error>>
    {
        let all = parse(r#"{"burnIn": true, "file": "vtt", "embed": true}"#)?
            .export(Path::new("missing/out.mp4"))?;
        assert!(all.burn_in && all.sidecar && all.embed);
        assert_eq!(all.sidecar_format, CaptionSidecar::WebVtt);
        let none = parse("{}")?.export(Path::new("missing/out.mp4"))?;
        assert!(!none.burn_in && !none.sidecar && !none.embed);
        assert_eq!(
            parse(r#"{"file": "SRT"}"#)?
                .export(Path::new("missing/out.mp4"))?
                .sidecar_format,
            CaptionSidecar::Srt
        );
        assert!(
            parse(r#"{"file": "ass"}"#)?
                .export(Path::new("missing/out.mp4"))
                .is_err()
        );
        assert!(
            parse(r#"{"burn": true}"#).is_err(),
            "unknown fields are refused"
        );
        assert_eq!(caption_file("webvtt")?, CaptionSidecar::WebVtt);
        let some = parse(r#"{"file": "srt", "embed": true, "tracks": [2, 0]}"#)?
            .export(Path::new("missing/out.mp4"))?;
        assert_eq!(some.tracks, Some(vec![2, 0]));
        assert!(some.includes(0) && !some.includes(1) && some.includes(2));
        assert!(none.includes(7), "no list means every track");
        for refused in [r#"{"tracks": []}"#, r#"{"tracks": [1, 1]}"#] {
            assert!(
                parse(refused)?
                    .export(Path::new("missing/out.mp4"))
                    .is_err(),
                "{refused}"
            );
        }
        assert!(parse(r#"{"tracks": [-1]}"#).is_err());
        assert_eq!(caption_tracks("0, 2")?, [0, 2]);
        assert!(caption_tracks("0,two").is_err());
        assert!(caption_tracks("").is_err());
        let directory =
            std::env::temp_dir().join(format!("prism-recipe-captions-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        std::fs::write(directory.join("out.srt"), "")?;
        let output = directory.join("out.mp4");
        let refused = parse(r#"{"file": "srt"}"#)?.export(&output);
        assert!(parse(r#"{"file": "vtt"}"#)?.export(&output).is_ok());
        std::fs::remove_dir_all(&directory)?;
        assert!(refused.is_err(), "an existing caption file is refused");
        Ok(())
    }
}

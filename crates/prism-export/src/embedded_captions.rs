//! Captions embedded in the exported file (`docs/QUESTIONS.md`, "Embedded
//! captions"): one MP4 timed-text (`mov_text`) subtitle stream per caption
//! track with captions, named after the track, the active track first and
//! on by default, tagged with the track's language when it has one
//! (`docs/QUESTIONS.md`, "Caption track languages"). Players list them in
//! their subtitle menu.
//!
//! The encoded video is remuxed once more with the subtitle streams added;
//! picture and sound are copied, not encoded again, so the step is quick
//! and is not cancelled midway.

use super::{CaptionExport, ExportError};
use prism_core::SequenceId;
use prism_project::{CaptionTrack, Project, write_srt};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The tracks to embed, active first, each with its name, language and
/// captions: those with captions that `options` includes.
#[must_use]
pub fn embedded_tracks(
    project: &Project,
    sequence_id: SequenceId,
    options: &CaptionExport,
) -> Vec<CaptionTrack> {
    let tracks = project.caption_tracks(sequence_id);
    let active = tracks.active;
    let mut ordered: Vec<(usize, CaptionTrack)> = tracks
        .tracks
        .into_iter()
        .enumerate()
        .filter(|(index, track)| !track.captions.is_empty() && options.includes(*index))
        .collect();
    ordered.sort_by_key(|(index, _)| (*index != active, *index));
    ordered.into_iter().map(|(_, track)| track).collect()
}

/// Temporary caption files, removed when dropped.
struct CaptionFiles(Vec<PathBuf>);

impl Drop for CaptionFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The remux arguments that copy `video` to `output` with one subtitle
/// stream per caption file, named and tagged after `tracks`.
fn arguments(
    video: &Path,
    files: &[PathBuf],
    tracks: &[CaptionTrack],
    output: &Path,
) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = ["-v", "error", "-i"].map(OsString::from).to_vec();
    arguments.push(video.as_os_str().to_owned());
    for file in files {
        arguments.extend(["-f", "srt", "-i"].map(OsString::from));
        arguments.push(file.as_os_str().to_owned());
    }
    arguments.extend(["-map", "0"].map(OsString::from));
    for input in 1..=files.len() {
        arguments.push(OsString::from("-map"));
        arguments.push(OsString::from(format!("{input}:0")));
    }
    arguments.extend(["-c", "copy", "-c:s", "mov_text"].map(OsString::from));
    for (stream, track) in tracks.iter().enumerate() {
        // MP4 keeps a stream's name as its handler name, which players list.
        arguments.push(OsString::from(format!("-metadata:s:s:{stream}")));
        arguments.push(OsString::from(format!("handler_name={}", track.name)));
        if let Some(language) = &track.language {
            arguments.push(OsString::from(format!("-metadata:s:s:{stream}")));
            arguments.push(OsString::from(format!("language={language}")));
        }
        arguments.push(OsString::from(format!("-disposition:s:{stream}")));
        arguments.push(OsString::from(if stream == 0 { "default" } else { "0" }));
    }
    arguments.extend(["-movflags", "+faststart", "-f", "mp4", "-y"].map(OsString::from));
    arguments.push(output.as_os_str().to_owned());
    arguments
}

/// Adds the sequence's caption tracks to the encoded `video` in place. Does
/// nothing when no track has captions.
pub(super) fn embed(
    ffmpeg: &Path,
    project: &Project,
    sequence_id: SequenceId,
    options: &CaptionExport,
    video: &Path,
) -> Result<(), ExportError> {
    let tracks = embedded_tracks(project, sequence_id, options);
    if tracks.is_empty() {
        return Ok(());
    }
    let mut files = CaptionFiles(Vec::new());
    for (index, track) in tracks.iter().enumerate() {
        let path = video.with_extension(format!("captions-{index}.srt"));
        std::fs::write(&path, write_srt(&track.captions)).map_err(ExportError::Io)?;
        files.0.push(path);
    }
    let muxed = video.with_extension("embedded.mp4");
    files.0.push(muxed.clone());
    let mut command = Command::new(ffmpeg);
    command.args(arguments(video, &files.0[..tracks.len()], &tracks, &muxed));
    let output = super::run_encoder(command, None)?;
    if !output.status.success() {
        return Err(ExportError::Encoder {
            status: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    std::fs::rename(&muxed, video).map_err(ExportError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::CaptionId;
    use prism_project::Caption;
    use prism_timeline::RationalTime;

    fn caption(text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::ZERO,
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
        }
    }

    #[test]
    fn the_active_track_comes_first_and_empty_tracks_are_left_out()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Embedded");
        let id = SequenceId::new();
        project.sequences.insert(
            id,
            prism_project::Sequence {
                id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        assert!(embedded_tracks(&project, id, &CaptionExport::default()).is_empty());
        project.set_captions(id, vec![caption("Hello")]);
        project.add_caption_track(id, "Empty")?;
        project.add_caption_track(id, "Español")?;
        project.set_captions(id, vec![caption("Hola")]);
        project.set_caption_track_language(id, 2, Some("spa"))?;
        let tracks = embedded_tracks(&project, id, &CaptionExport::default());
        let names: Vec<&str> = tracks.iter().map(|track| track.name.as_str()).collect();
        assert_eq!(names, ["Español", "Captions"]);

        let files = [PathBuf::from("a.srt"), PathBuf::from("b.srt")];
        let arguments: Vec<String> =
            arguments(Path::new("v.mp4"), &files, &tracks, Path::new("o.mp4"))
                .into_iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
        let joined = arguments.join(" ");
        assert!(
            joined.contains("-map 0 -map 1:0 -map 2:0 -c copy -c:s mov_text"),
            "{joined}"
        );
        assert!(
            joined.contains("-metadata:s:s:0 handler_name=Español -metadata:s:s:0 language=spa"),
            "{joined}"
        );
        assert!(
            joined.contains("-disposition:s:0 default -metadata:s:s:1 handler_name=Captions"),
            "{joined}"
        );
        assert!(
            joined.ends_with("-disposition:s:1 0 -movflags +faststart -f mp4 -y o.mp4"),
            "{joined}"
        );
        Ok(())
    }
}

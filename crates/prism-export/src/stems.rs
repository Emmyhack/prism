//! Stems (`docs/QUESTIONS.md`, "Audio stems (#674)"): one export also writes
//! each audio track's, or each submix bus's, part of the mix as its own
//! 24-bit 48 kHz stereo WAV beside the output, for delivery and for mixing
//! elsewhere. Each stem is rendered by the shared mix with every other
//! track silenced, so effects, automation, ducking and the bus it feeds
//! shape it exactly as in the master. Stems are taken before loudness
//! normalisation.

use super::mix_export::MixAudioFile;
use super::{ExportCancellation, ExportError, TemporaryExport, run_encoder, temporary_output_path};
use prism_audio::MIX_SAMPLE_RATE;
use prism_core::{SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Which stems an export writes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StemSet {
    /// None: the master only.
    #[default]
    None,
    /// One per audio track heard in the master.
    Tracks,
    /// One per submix bus with tracks heard in the master, and one for the
    /// tracks that feed the master directly.
    Submixes,
}

/// One stem to write: its name, the tracks it carries and its file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stem {
    /// The name in its file name, such as `A1 Dialogue` or a bus's name.
    pub name: String,
    /// The audio tracks it carries.
    pub tracks: Vec<TrackId>,
    /// Where it is written.
    pub path: PathBuf,
}

/// The audio tracks of `sequence_id` heard in the master, with their
/// labels (`A1`, or `A1 Dialogue` when named): unmuted, and soloed when
/// any track is.
fn heard_tracks(project: &Project, sequence_id: SequenceId) -> Vec<(TrackId, String)> {
    let Some(sequence) = project.sequences.get(&sequence_id) else {
        return Vec::new();
    };
    let audio: Vec<_> = sequence
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Audio)
        .collect();
    let soloing = audio.iter().any(|track| project.track_audio(track.id).solo);
    audio
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            !track.muted
                && !track.clips.is_empty()
                && (!soloing || project.track_audio(track.id).solo)
        })
        .map(|(index, track)| {
            let number = format!("A{}", index + 1);
            let label = project
                .track_name(track.id)
                .map_or_else(|| number.clone(), |name| format!("{number} {name}"));
            (track.id, label)
        })
        .collect()
}

/// A name made safe for a file name: path and reserved characters become
/// `-`, and surrounding spaces and dots go.
fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    safe.trim_matches(|c: char| c == ' ' || c == '.').to_owned()
}

/// The stems `set` makes of `sequence_id`, written beside `output` as
/// `<output name> <stem name>.wav`; names repeated get a number.
#[must_use]
pub fn stems(project: &Project, sequence_id: SequenceId, output: &Path, set: StemSet) -> Vec<Stem> {
    let heard = heard_tracks(project, sequence_id);
    let groups: Vec<(String, Vec<TrackId>)> = match set {
        StemSet::None => Vec::new(),
        StemSet::Tracks => heard
            .into_iter()
            .map(|(track, label)| (label, vec![track]))
            .collect(),
        StemSet::Submixes => {
            let audio = project.audio();
            let mut groups: Vec<(String, Vec<TrackId>)> = audio
                .submixes
                .iter()
                .map(|(bus, submix)| {
                    let tracks = heard
                        .iter()
                        .filter(|(track, _)| audio.track_submixes.get(track) == Some(bus))
                        .map(|(track, _)| *track)
                        .collect();
                    (submix.name.clone(), tracks)
                })
                .collect();
            let direct = heard
                .iter()
                .filter(|(track, _)| {
                    audio
                        .track_submixes
                        .get(track)
                        .is_none_or(|bus| !audio.submixes.contains_key(bus))
                })
                .map(|(track, _)| *track)
                .collect();
            groups.push(("Master".to_owned(), direct));
            groups.retain(|(_, tracks)| !tracks.is_empty());
            groups
        }
    };
    let base = output
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let folder = output.parent().unwrap_or_else(|| Path::new(""));
    let mut made: Vec<Stem> = Vec::new();
    for (name, tracks) in groups {
        let safe = file_safe(&name);
        let mut file = format!("{base} {safe}.wav");
        let mut count = 2;
        while made.iter().any(|stem| {
            stem.path
                .file_name()
                .is_some_and(|taken| taken == file.as_str())
        }) {
            file = format!("{base} {safe} {count}.wav");
            count += 1;
        }
        made.push(Stem {
            name,
            tracks,
            path: folder.join(file),
        });
    }
    made
}

/// Refuses before any work when a stem would replace a file, or when
/// stems are to go inside an audio-only file, which holds one mix (#676).
pub(super) fn check(
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
    (set, in_file, format): (StemSet, bool, super::ExportFormat),
) -> Result<(), ExportError> {
    if in_file {
        if set != StemSet::None && format.is_audio_only() {
            return Err(ExportError::StemsNeedVideo);
        }
        return Ok(());
    }
    let planned = stems(project, sequence_id, output, set);
    if let Some(stem) = planned.iter().find(|stem| stem.path.exists()) {
        return Err(ExportError::SidecarExists(stem.path.clone()));
    }
    Ok(())
}

/// Adds `set`'s stems of `sequence_id` over `duration` to the finished
/// `video` as audio streams after its `existing` ones (the mix, or none
/// when it is silent) (#676), each in `format`'s audio codec at `kbps` and
/// titled with its name. The stems are named as if written beside
/// `output`. Returns their names, in stream order.
pub(super) fn embed(
    tools: (&Path, &Path),
    project: &Project,
    (sequence_id, duration): (SequenceId, RationalTime),
    (video, output, set, existing): (&Path, &Path, StemSet, usize),
    (format, kbps): (super::ExportFormat, u32),
    cancellation: Option<&ExportCancellation>,
) -> Result<Vec<String>, ExportError> {
    let planned = stems(project, sequence_id, output, set);
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    let mut mixes = Vec::new();
    let mut command = Command::new(tools.0);
    command
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(video);
    for (index, stem) in planned.iter().enumerate() {
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let mix = MixAudioFile::render_tracks(
            tools,
            project,
            (sequence_id, &stem.tracks),
            duration,
            // A file name of its own: the mix replaces the extension.
            &video.with_file_name(format!(
                "{}.stem-{index}.tmp",
                video.file_stem().unwrap_or_default().to_string_lossy()
            )),
            cancellation,
        )?;
        stem_input(&mut command, mix.as_ref(), duration);
        mixes.push(mix);
    }
    command.args(["-map", "0"]);
    for input in 1..=planned.len() {
        command.arg("-map").arg(format!("{input}:a:0"));
    }
    command.args(["-c", "copy"]);
    let codec = format.audio_arguments(kbps);
    for (offset, stem) in planned.iter().enumerate() {
        let stream = existing + offset;
        for pair in codec.chunks(2) {
            if let [flag, value] = pair {
                command.arg(format!("{flag}:{stream}")).arg(value);
            }
        }
        for key in ["title", "handler_name"] {
            command
                .arg(format!("-metadata:s:a:{stream}"))
                .arg(format!("{key}={}", stem.name));
        }
        command.arg(format!("-disposition:a:{stream}")).arg("0");
    }
    let muxed = video.with_extension(format!("stems.{}", format.extension()));
    command.args(format.container_arguments()).arg(&muxed);
    let result = run_encoder(command, cancellation)?;
    drop(mixes);
    if !result.status.success() {
        let _ = std::fs::remove_file(&muxed);
        return Err(ExportError::Encoder {
            status: result.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
        });
    }
    std::fs::rename(&muxed, video).map_err(ExportError::Io)?;
    Ok(planned.into_iter().map(|stem| stem.name).collect())
}

/// Adds one stem's sound as an input: its rendered mix, or silence over
/// `duration` when nothing in it is audible.
fn stem_input(command: &mut Command, mix: Option<&MixAudioFile>, duration: RationalTime) {
    match mix {
        Some(mix) => {
            command
                .args(["-f", "f32le", "-ar"])
                .arg(MIX_SAMPLE_RATE.to_string())
                .args(["-ac", "2", "-i"])
                .arg(mix.path());
        }
        None => {
            command
                .args(["-f", "lavfi", "-t"])
                .arg(format!("{:.6}", duration.as_seconds_f64()))
                .args(["-i"])
                .arg(format!("anullsrc=r={MIX_SAMPLE_RATE}:cl=stereo"));
        }
    }
}

/// Writes `set`'s stems of `sequence_id` over `duration` beside `output`;
/// a stem with nothing audible is written as silence, so every stem lines
/// up with the master. Returns the files written.
pub(super) fn write(
    tools: (&Path, &Path),
    project: &Project,
    (sequence_id, duration): (SequenceId, RationalTime),
    (output, set): (&Path, StemSet),
    cancellation: Option<&ExportCancellation>,
) -> Result<Vec<PathBuf>, ExportError> {
    let mut written = Vec::new();
    for stem in stems(project, sequence_id, output, set) {
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let guard = TemporaryExport::new(temporary_output_path(&stem.path)?);
        let mix = MixAudioFile::render_tracks(
            tools,
            project,
            (sequence_id, &stem.tracks),
            duration,
            guard.path(),
            cancellation,
        )?;
        let mut command = Command::new(tools.0);
        command.args(["-v", "error", "-nostdin", "-y"]);
        stem_input(&mut command, mix.as_ref(), duration);
        command
            .args(["-c:a", "pcm_s24le", "-f", "wav"])
            .arg(guard.path());
        let result = run_encoder(command, cancellation)?;
        if !result.status.success() {
            return Err(ExportError::Encoder {
                status: result.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
            });
        }
        drop(mix);
        guard.finalize(&stem.path)?;
        written.push(stem.path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::{StemSet, file_safe, stems};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{AudioSubmix, Project, TrackKind};
    use prism_timeline::RationalTime;
    use std::path::Path;

    #[test]
    fn stems_are_named_by_track_or_bus_and_skip_what_is_not_heard()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Stems");
        let (media, sequence_id) = (MediaAssetId::new(), SequenceId::new());
        let tracks = [
            TrackId::new(),
            TrackId::new(),
            TrackId::new(),
            TrackId::new(),
        ];
        let mut commands = vec![
            Command::ImportMedia {
                id: media,
                source_path: "/media/tone.wav".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
        ];
        for (index, track) in tracks.iter().enumerate() {
            commands.push(Command::CreateTrack {
                sequence_id,
                id: *track,
                kind: TrackKind::Audio,
            });
            // The fourth track is empty.
            if index < 3 {
                commands.push(Command::InsertClip {
                    sequence_id,
                    track_id: *track,
                    id: ClipId::new(),
                    media_id: media,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(1),
                });
            }
        }
        CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
        project.set_track_name(tracks[0], "Dialogue/VO");
        let output = Path::new("/out/film.mov");
        let names = |set| {
            stems(&project, sequence_id, output, set)
                .into_iter()
                .map(|stem| stem.path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert!(names(StemSet::None).is_empty());
        assert_eq!(
            names(StemSet::Tracks),
            [
                "/out/film A1 Dialogue-VO.wav",
                "/out/film A2.wav",
                "/out/film A3.wav"
            ]
        );
        // A bus carrying A2 and A3; A1 feeds the master directly.
        project.set_audio_submix(
            1,
            Some(AudioSubmix {
                name: "Music".to_owned(),
                ..AudioSubmix::default()
            }),
        );
        project.set_track_submix(tracks[1], Some(1));
        project.set_track_submix(tracks[2], Some(1));
        let planned = stems(&project, sequence_id, output, StemSet::Submixes);
        assert_eq!(
            planned
                .iter()
                .map(|stem| (stem.name.as_str(), stem.tracks.len()))
                .collect::<Vec<_>>(),
            [("Music", 2), ("Master", 1)]
        );
        assert_eq!(file_safe(" a:b. "), "a-b");
        Ok(())
    }
}

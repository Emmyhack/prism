//! Track input recording (`docs/QUESTIONS.md`, "Track input recording").
//!
//! Each audio strip's R button arms its track. The Mixer's Record button
//! starts capturing the default input into a WAV file beside the project
//! and plays the sequence from the playhead. Stop ends the take. The file is
//! imported and overwritten onto every armed track from where the take
//! began, as one undoable "Record Audio" edit.

use super::audio_tracks;
use crate::native_ui::PrismStudio;
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::runtime::NativeExportRuntime;
use prism_audio_output::{CpalInput, InputTap, SimulatedInput, WavWriter};
use prism_commands::{Command, EditPlacement};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};

/// Seconds of input the capture ring holds between polls.
const RING_SECONDS: usize = 10;

/// Keeps the input device running; dropping it stops capture.
enum Input {
    Device { _input: CpalInput },
    Simulated { _input: SimulatedInput },
}

/// A take in progress.
pub(in crate::native_ui) struct InputRecording {
    input: Option<Input>,
    tap: InputTap,
    writer: WavWriter,
    path: PathBuf,
    sample_rate: u32,
    sequence_id: SequenceId,
    tracks: Vec<TrackId>,
    start: RationalTime,
    buffer: Vec<f32>,
}

impl InputRecording {
    /// Moves every captured frame into the file.
    fn drain(&mut self) -> std::io::Result<()> {
        loop {
            let frames = self.tap.ring.pop(&mut self.buffer);
            if frames == 0 {
                return Ok(());
            }
            self.writer.write(&self.buffer[..frames * 2])?;
        }
    }

    fn seconds(&self) -> u64 {
        self.writer.frames() / u64::from(self.sample_rate.max(1))
    }
}

/// The folder beside `project_path` that holds its recordings.
pub(super) fn recordings_folder(project_path: &Path) -> PathBuf {
    let stem = project_path
        .file_stem()
        .map_or_else(|| "Project".into(), |stem| stem.to_string_lossy());
    project_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{stem} Recorded Audio"))
}

/// The first unused "Take NNN.wav" in `folder`.
pub(super) fn next_take(folder: &Path) -> PathBuf {
    (1_u32..=9_999)
        .map(|take| folder.join(format!("Take {take:03}.wav")))
        .find(|path| !path.exists())
        .unwrap_or_else(|| folder.join("Take.wav"))
}

/// The armed tracks of the active sequence that can take a recording:
/// audio tracks that are not locked, in timeline order.
fn recording_tracks(project: &Project, armed: &[TrackId]) -> Vec<TrackId> {
    audio_tracks(project)
        .into_iter()
        .map(|(_, track)| track)
        .filter(|track| armed.contains(&track.id) && !track.locked)
        .map(|track| track.id)
        .collect()
}

/// "Recording 1:05" for a take `seconds` long.
fn status(seconds: u64) -> String {
    format!("Recording {}:{:02}", seconds / 60, seconds % 60)
}

/// Opens the input: the system default, or a simulated tone in tests and
/// with `PRISM_AUDIO_INPUT=simulated`.
fn open_input(tap: &InputTap) -> Result<(Input, u32), String> {
    let simulated = cfg!(test)
        || std::env::var_os("PRISM_AUDIO_INPUT").is_some_and(|value| value == "simulated");
    if simulated {
        let input = SimulatedInput::start(tap.clone(), 480, 440.0, 0.25);
        let rate = input.sample_rate();
        return Ok((Input::Simulated { _input: input }, rate));
    }
    let input = CpalInput::start(tap.clone()).map_err(|error| {
        format!("{error} · check that Prism may use the microphone in system settings")
    })?;
    let rate = input.sample_rate();
    Ok((Input::Device { _input: input }, rate))
}

impl NativeExportRuntime {
    /// Whether a take is being recorded.
    pub(in crate::native_ui) fn recording_input(&self) -> bool {
        self.input_recording.borrow().is_some()
    }

    /// Arms or disarms the track on Mixer strip `strip`.
    pub(super) fn toggle_record_arm(&self, ui: &PrismStudio, strip: i32) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let tracks = audio_tracks(project);
        let (_, track) = tracks
            .get(usize::try_from(strip).map_err(|error| error.to_string())?)
            .ok_or("Audio track unavailable")?;
        let mut armed = ui.record_armed();
        if let Some(at) = armed.iter().position(|id| *id == track.id) {
            armed.remove(at);
        } else {
            armed.push(track.id);
        }
        ui.set_record_armed(armed);
        super::apply_mixer(ui, project);
        Ok(())
    }

    /// The Mixer's Record button: starts a take and playback, or stops them.
    pub(super) fn toggle_input_recording(&self, ui: &PrismStudio) -> Result<(), String> {
        if self.recording_input() {
            self.stop_playback(ui);
            return Ok(());
        }
        let (sequence_id, tracks, folder) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            let tracks = recording_tracks(project, &ui.record_armed());
            if tracks.is_empty() {
                return Err("Arm an unlocked audio track with its R button first".to_owned());
            }
            let path = self.project_path.borrow().clone();
            let folder = recordings_folder(&path.ok_or("Save the project first")?);
            (sequence_id, tracks, folder)
        };
        if self.playing.get() {
            self.stop_playback(ui);
        }
        std::fs::create_dir_all(&folder)
            .map_err(|error| format!("Could not create {}: {error}", folder.display()))?;
        let path = next_take(&folder);
        let tap = InputTap::new(prism_audio::MIX_SAMPLE_RATE as usize * RING_SECONDS);
        let (input, sample_rate) = open_input(&tap)?;
        let writer = WavWriter::create(&path, sample_rate)
            .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        *self.input_recording.borrow_mut() = Some(InputRecording {
            input: Some(input),
            tap,
            writer,
            path,
            sample_rate,
            sequence_id,
            tracks,
            start: self.playhead.get(),
            buffer: vec![0.0; 8_192],
        });
        ui.set_input_recording(status(0).into());
        self.handle("playback.play_pause", ui)
    }

    /// Writes what the input captured since the last poll.
    pub(in crate::native_ui) fn drain_input_recording(&self, ui: &PrismStudio) {
        let failed = {
            let mut recording = self.input_recording.borrow_mut();
            let Some(take) = recording.as_mut() else {
                return;
            };
            match take.drain() {
                Ok(()) => {
                    let text = status(take.seconds());
                    if ui.get_input_recording().as_str() != text {
                        ui.set_input_recording(text.into());
                    }
                    None
                }
                Err(error) => recording
                    .take()
                    .map(|take| format!("Recording stopped: {error} ({})", take.path.display())),
            }
        };
        if let Some(message) = failed {
            ui.set_input_recording("".into());
            ui.set_feedback(message.into());
        }
    }

    /// Ends the take and places it on the armed tracks as one edit.
    pub(in crate::native_ui) fn finish_input_recording(&self, ui: &PrismStudio) {
        let Some(mut take) = self.input_recording.borrow_mut().take() else {
            return;
        };
        ui.set_input_recording("".into());
        // Stop capture first so the last frames are in the ring.
        take.input = None;
        if let Err(error) = take.drain() {
            ui.set_feedback(format!("Recording failed: {error}").into());
            return;
        }
        let dropped = take.tap.dropped.load(std::sync::atomic::Ordering::Relaxed);
        let path = take.path.clone();
        let frames = match take.writer.finish() {
            Ok(frames) => frames,
            Err(error) => {
                ui.set_feedback(format!("Recording failed: {error}").into());
                return;
            }
        };
        if frames == 0 {
            let _ = std::fs::remove_file(&path);
            ui.set_feedback("Nothing was recorded".into());
            return;
        }
        let result = RationalTime::new(i64::try_from(frames).unwrap_or(i64::MAX), take.sample_rate)
            .map_err(|error| error.to_string())
            .and_then(|duration| {
                self.place_take(
                    ui,
                    (take.sequence_id, &take.tracks, take.start),
                    &path,
                    duration,
                )
            });
        match result {
            Err(error) => ui.set_feedback(
                format!("Could not add the recording ({}): {error}", path.display()).into(),
            ),
            Ok(()) if dropped > 0 => ui.set_feedback(
                format!("Recorded with {dropped} frames lost · the computer fell behind").into(),
            ),
            Ok(()) => ui.set_feedback(
                format!(
                    "Recorded {} onto {} track{}",
                    path.file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                    take.tracks.len(),
                    if take.tracks.len() == 1 { "" } else { "s" }
                )
                .into(),
            ),
        }
    }

    /// Imports the take and overwrites it onto its tracks from its start.
    fn place_take(
        &self,
        ui: &PrismStudio,
        (sequence_id, tracks, start): (SequenceId, &[TrackId], RationalTime),
        path: &Path,
        duration: RationalTime,
    ) -> Result<(), String> {
        let media_id = MediaAssetId::new();
        let end = start
            .checked_add(duration)
            .map_err(|error| error.to_string())?;
        let split_ids = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.sequences.get(&sequence_id))
                .ok_or("The recorded sequence is gone")?;
            crate::native_ui::link_edits::overwrite_split_ids(sequence, tracks, start, end)
        };
        let placements = tracks
            .iter()
            .map(|track_id| EditPlacement {
                track_id: *track_id,
                clip_id: ClipId::new(),
                media_id,
                source_start: RationalTime::ZERO,
                source_duration: duration,
            })
            .collect();
        self.commit_commands(
            ui,
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: path.to_string_lossy().into_owned(),
                },
                Command::OverwriteEdit {
                    sequence_id,
                    time: start,
                    placements,
                    split_ids,
                    link_id: None,
                },
            ],
            "Record Audio",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{next_take, recordings_folder, status};
    use std::path::Path;

    #[test]
    fn takes_go_beside_the_project_and_count_up() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            recordings_folder(Path::new("/work/Film.prism")),
            Path::new("/work/Film Recorded Audio")
        );
        let folder = std::env::temp_dir().join(format!("prism-takes-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        assert_eq!(next_take(&folder), folder.join("Take 001.wav"));
        std::fs::write(folder.join("Take 001.wav"), b"")?;
        assert_eq!(next_take(&folder), folder.join("Take 002.wav"));
        std::fs::remove_dir_all(&folder)?;
        assert_eq!(status(65), "Recording 1:05");
        Ok(())
    }
}

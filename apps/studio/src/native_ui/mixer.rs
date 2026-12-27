//! Studio mixer (Task 8 contract item 10): per-audio-track gain, pan, mute,
//! solo and meters, a master strip, and clip fades in the inspector.
//!
//! Every change is an audio command, so it is validated, saved and undoable
//! like any other edit. Meters show post-fader levels of the playing mix on
//! a -60 to 0 dBFS scale with a one-second peak hold; they rest at zero when
//! nothing plays.

mod automation_pass;
mod automation_record;
pub(super) mod history;
mod input_record;
mod inserts;
pub(super) mod track_loudness;

pub(super) use automation_record::Recording;
pub(super) use input_record::InputRecording;

use super::preview::{parse_timing, timing_text};
use super::runtime::NativeExportRuntime;
use super::toolkit::Model;
use super::{MixerTrackItem, PrismStudio, TrackItem};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_audio_output::PeakHold;
use prism_commands::{AudioCommand, Command};
use prism_core::{SequenceId, TrackId};
use prism_project::{MAX_AUDIO_GAIN, Project, TrackKind};
use std::collections::BTreeMap;
use std::time::Instant;

#[derive(Clone, Copy)]
pub(super) enum FadeEdit {
    Apply,
    Remove,
    Resize(f32),
}

/// Track automation and submix routing edits for the Mixer.
fn routing_command(
    project: &Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    action: &str,
    value: &str,
) -> Result<(Command, &'static str), String> {
    Ok(match action {
        "clear-automation" => (
            Command::Audio(AudioCommand::ClearTrackGainAutomation {
                sequence_id,
                track_id,
            }),
            "Clear Track Automation",
        ),
        "automation-mode" => {
            let mode = match value.to_ascii_lowercase().as_str() {
                "read" => prism_project::TrackAutomationMode::Read,
                "touch" => prism_project::TrackAutomationMode::Touch,
                "latch" => prism_project::TrackAutomationMode::Latch,
                "write" => prism_project::TrackAutomationMode::Write,
                _ => return Err("Choose Read, Touch, Latch or Write".to_owned()),
            };
            (
                Command::Audio(AudioCommand::SetTrackAutomationMode {
                    sequence_id,
                    track_id,
                    mode,
                }),
                "Track Automation Mode",
            )
        }
        "submix-route" => {
            let submix_id = if value == "0" {
                None
            } else {
                Some(value.parse::<u8>().map_err(|_| "Invalid submix")?)
            };
            (
                Command::Audio(AudioCommand::SetTrackSubmix {
                    sequence_id,
                    track_id,
                    submix_id,
                }),
                "Route Track",
            )
        }
        _ => {
            let id = project
                .track_submix(track_id)
                .ok_or("Route this track to a submix first")?;
            let mut bus = project
                .audio()
                .submixes
                .get(&id)
                .cloned()
                .ok_or("Submix unavailable")?;
            if action == "submix-gain" {
                bus.gain = step_or_parse_gain(bus.gain, "gain", value)?;
            } else {
                bus.pan = parse_pan(value)?;
            }
            (
                Command::Audio(AudioCommand::SetSubmixControls {
                    sequence_id,
                    submix_id: id,
                    gain: bus.gain,
                    pan: bus.pan,
                }),
                "Submix Controls",
            )
        }
    })
}

fn track_effect_command(
    sequence_id: SequenceId,
    track_id: TrackId,
    controls: prism_project::TrackAudio,
    action: &str,
    value: &str,
) -> Result<(Command, &'static str), String> {
    if action == "limiter" {
        let ceiling_db = if value.trim().eq_ignore_ascii_case("off") {
            None
        } else {
            Some(
                value
                    .trim()
                    .parse()
                    .map_err(|_| "Enter a ceiling from -40 to 0 dBFS, or Off")?,
            )
        };
        return Ok((
            Command::Audio(AudioCommand::SetTrackLimiter {
                sequence_id,
                track_id,
                ceiling_db,
            }),
            "Track limiter",
        ));
    }
    let (stereo_width, invert_polarity) = if action == "stereo-width" {
        let width = value
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse::<f32>()
            .map_err(|_| "Enter a stereo width from 0% to 200%")?;
        (width / 100.0, controls.invert_polarity)
    } else {
        (controls.stereo_width, !controls.invert_polarity)
    };
    Ok((
        Command::Audio(AudioCommand::SetTrackEffects {
            sequence_id,
            track_id,
            stereo_width,
            invert_polarity,
        }),
        "Track effects",
    ))
}

/// The `voice`, `duck` and `duck-*` strip actions: voice and ducking
/// exclude each other, so switching one on switches the other off.
fn ducking_command(
    sequence_id: SequenceId,
    track_id: TrackId,
    controls: prism_project::TrackAudio,
    action: &str,
    value: &str,
) -> Result<(Command, &'static str), String> {
    let number = |unit: &str, hint: &'static str| {
        value
            .trim()
            .trim_end_matches(unit)
            .trim()
            .replace('−', "-")
            .parse::<f32>()
            .map_err(|_| hint.to_owned())
    };
    let current = controls.ducking.unwrap_or_default();
    let (voice, ducking) = match action {
        "voice" => (!controls.voice, None),
        "duck" => (
            false,
            controls
                .ducking
                .is_none()
                .then_some(prism_project::Ducking::default()),
        ),
        "duck-depth" => (
            false,
            Some(prism_project::Ducking {
                depth_db: number("dB", "Enter a depth from 1 to 40 dB")?.abs(),
                ..current
            }),
        ),
        "duck-threshold" => (
            false,
            Some(prism_project::Ducking {
                threshold_db: number("dBFS", "Enter a threshold from -70 to -10 dBFS")?,
                ..current
            }),
        ),
        _ => (
            false,
            Some(prism_project::Ducking {
                fade_ms: number("ms", "Enter a fade from 10 to 2000 ms")?,
                ..current
            }),
        ),
    };
    Ok((
        Command::Audio(AudioCommand::SetTrackDucking {
            sequence_id,
            track_id,
            voice,
            ducking,
        }),
        "Track ducking",
    ))
}

/// Bottom of the meter scale.
const METER_FLOOR_DB: f32 = -60.0;

/// Maps a dBFS value to the shared meter scale.
pub(super) fn meter_db_position(db: f32) -> f32 {
    ((db - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0)
}

fn latch_master_clips(previous: [bool; 2], peaks: [f32; 2]) -> [bool; 2] {
    std::array::from_fn(|channel| previous[channel] || peaks[channel] >= 1.0)
}

/// Peak holds for each track and the master bus.
#[derive(Default)]
pub(super) struct MeterHolds {
    tracks: BTreeMap<TrackId, PeakHold>,
    master: PeakHold,
    master_left: PeakHold,
    master_right: PeakHold,
}

/// A loudness reading for the Mixer: one decimal, or a dash below the
/// -70 LUFS gate (silence, or not enough audio yet).
pub(super) fn loudness_text(lufs: f32) -> String {
    if lufs >= -70.0 && lufs.is_finite() {
        format!("{lufs:.1}")
    } else {
        "—".to_owned()
    }
}

/// The loudness range reading: one decimal once integrated loudness has a
/// reading, else a dash.
pub(super) fn range_text(range: f32, integrated: f32) -> String {
    if integrated >= -70.0 && integrated.is_finite() {
        format!("{range:.1} LU")
    } else {
        "—".to_owned()
    }
}

/// The highest true peak, and whether it passed `ceiling_dbtp` (the export
/// target's ceiling); a dash for silence.
pub(super) fn true_peak_text(dbtp: f32, ceiling_dbtp: f32) -> (String, bool) {
    if dbtp.is_finite() && dbtp >= -70.0 {
        (format!("{dbtp:.1}"), dbtp > ceiling_dbtp)
    } else {
        ("—".to_owned(), false)
    }
}

/// How far integrated loudness is from the export target: "On target"
/// within 1 LU, else the signed gap; None without a reading.
pub(super) fn target_gap(integrated: f32, target_lufs: f32) -> Option<(String, bool)> {
    if !(integrated >= -70.0 && integrated.is_finite()) {
        return None;
    }
    let gap = integrated - target_lufs;
    Some(if gap.abs() <= 1.0 {
        ("On target".to_owned(), true)
    } else {
        (format!("{gap:+.1} LU"), false)
    })
}

/// Maps an amplitude to the 0-1 meter scale.
pub(super) fn meter_position(amplitude: f32) -> f32 {
    if amplitude <= 0.0 || !amplitude.is_finite() {
        return 0.0;
    }
    meter_db_position(20.0 * amplitude.log10())
}

/// Linear gain as dB text; silence is "−∞ dB".
pub(super) fn gain_db_text(gain: f32) -> String {
    if gain <= 0.0 {
        "−∞ dB".to_owned()
    } else {
        format!("{:+.1} dB", 20.0 * gain.log10())
    }
}

/// Parses dB text ("-6", "+3.5 dB", "-inf", "−∞") to a linear gain.
pub(super) fn parse_gain_db(text: &str) -> Result<f32, String> {
    let text = text.trim().trim_end_matches("dB").trim();
    if matches!(text, "-inf" | "−∞" | "-∞" | "−inf") {
        return Ok(0.0);
    }
    let db: f32 = text
        .replace('−', "-")
        .parse()
        .map_err(|_| "Enter a gain in dB, such as -6 or +3, or -inf for silence".to_owned())?;
    let gain = 10_f32.powf(db / 20.0);
    if !gain.is_finite() || gain > MAX_AUDIO_GAIN * 1.000_01 {
        return Err("Gain can be at most +12 dB".to_owned());
    }
    Ok(gain.min(MAX_AUDIO_GAIN))
}

/// Pan as text: "C", "L35" or "R100".
pub(super) fn pan_text(pan: f32) -> String {
    let percent = (pan * 100.0).round();
    if percent.abs() < 0.5 {
        "C".to_owned()
    } else if percent < 0.0 {
        format!("L{}", -percent)
    } else {
        format!("R{percent}")
    }
}

/// Parses "C", "L35", "R100" or a number from -1 to 1.
pub(super) fn parse_pan(text: &str) -> Result<f32, String> {
    let text = text.trim().to_ascii_uppercase();
    let invalid = || "Enter a pan from L100 to R100, C, or a number from -1 to 1".to_owned();
    let pan = if text == "C" {
        0.0
    } else if let Some(left) = text.strip_prefix('L') {
        -left.parse::<f32>().map_err(|_| invalid())? / 100.0
    } else if let Some(right) = text.strip_prefix('R') {
        right.parse::<f32>().map_err(|_| invalid())? / 100.0
    } else {
        text.parse::<f32>().map_err(|_| invalid())?
    };
    if (-1.0..=1.0).contains(&pan) {
        Ok(pan)
    } else {
        Err(invalid())
    }
}

/// Audio tracks of the first sequence with their sequence row.
pub(super) fn audio_tracks(project: &Project) -> Vec<(usize, &prism_project::Track)> {
    project
        .active_sequence()
        .map(|sequence| {
            sequence
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.kind == TrackKind::Audio)
                .collect()
        })
        .unwrap_or_default()
}

/// Rebuilds the Mixer rows and master gain from the project.
pub(super) fn apply_mixer(ui: &PrismStudio, project: &Project) {
    // A Loudness panel source that is no longer an audio track falls back
    // to the mix.
    if let Some(source) = ui.loudness_source()
        && !audio_tracks(project)
            .iter()
            .any(|(_, track)| track.id == source)
    {
        ui.set_loudness_source(None);
        ui.clear_master_loudness_history();
        track_loudness::show(ui, None);
    }
    let names = project
        .active_sequence()
        .map(|sequence| super::track_layout::placements(&sequence.tracks))
        .unwrap_or_default();
    let rows: Vec<MixerTrackItem> = audio_tracks(project)
        .into_iter()
        .map(|(row, track)| {
            let controls = project.track_audio(track.id);
            let submix_id = project.track_submix(track.id);
            let submix = submix_id.and_then(|id| project.audio().submixes.get(&id));
            let displayed_gain = project
                .track_gain_keyframes(track.id)
                .last()
                .map_or(controls.gain, |point| point.value);
            let automation_mode = match project.track_automation_mode(track.id) {
                prism_project::TrackAutomationMode::Read => "Read",
                prism_project::TrackAutomationMode::Touch => "Touch",
                prism_project::TrackAutomationMode::Latch => "Latch",
                prism_project::TrackAutomationMode::Write => "Write",
            };
            MixerTrackItem {
                track_index: i32::try_from(row).unwrap_or(-1),
                name: {
                    let code = names.get(row).map_or_else(
                        || format!("A{}", row + 1),
                        |placement| placement.name.clone(),
                    );
                    project
                        .track_name(track.id)
                        .map_or(code.clone(), |name| format!("{code} \u{b7} {name}"))
                        .into()
                },
                gain_db: gain_db_text(displayed_gain).into(),
                pan: pan_text(controls.pan).into(),
                submix_ids: project
                    .audio()
                    .submixes
                    .keys()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
                    .into(),
                submix_id: submix_id.map_or(0, i32::from),
                submix_name: submix
                    .map_or_else(|| "Master".to_owned(), |bus| bus.name.clone())
                    .into(),
                submix_gain_db: submix
                    .map_or_else(|| "0.0 dB".to_owned(), |bus| gain_db_text(bus.gain))
                    .into(),
                submix_pan: submix
                    .map_or_else(|| "C".to_owned(), |bus| pan_text(bus.pan))
                    .into(),
                automation_mode: automation_mode.into(),
                has_automation: !project.track_gain_keyframes(track.id).is_empty(),
                armed: ui.record_armed().contains(&track.id),
                loudness: ui.track_loudness(track.id),
                loudness_source: ui.loudness_source() == Some(track.id),
                inserts: project.track_audio_effects(track.id).to_vec(),
                plugin_inserts: super::plugins_ui::plugin_rows(
                    project,
                    project.track_audio_effects(track.id),
                ),
                stereo_width: controls.stereo_width,
                invert_polarity: controls.invert_polarity,
                limiter_db: controls.limiter_db,
                voice: controls.voice,
                ducking: controls.ducking,
                muted: track.muted,
                solo: controls.solo,
                level: 0.0,
                hold: 0.0,
                clipped: false,
            }
        })
        .collect();
    ui.set_mixer_tracks(super::toolkit::list(rows));
    let master = project
        .active_sequence_key()
        .map_or(1.0, |sequence_id| project.master_gain(*sequence_id));
    ui.set_master_gain_db(gain_db_text(master).into());
}

/// The solo flag for a track row header.
pub(super) fn track_solo(project: &Project, track_id: TrackId) -> bool {
    project.track_audio(track_id).solo
}

fn set_track_levels(ui: &PrismStudio, row: usize, level: f32, hold: f32) {
    let tracks = ui.get_tracks();
    if let Some(item) = tracks.row_data(row)
        && (item.level - level).abs() + (item.hold - hold).abs() > 1e-4
    {
        tracks.set_row_data(
            row,
            TrackItem {
                level,
                hold,
                ..item
            },
        );
    }
}

impl NativeExportRuntime {
    /// Refreshes meters from the playing mix, or rests them at zero.
    pub(super) fn update_meters(&self, ui: &PrismStudio) {
        let snapshot = self
            .mix_playback
            .borrow()
            .as_ref()
            .map(super::mix_playback::MixPlayback::meters);
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return;
        };
        let Some(sequence) = project.active_sequence() else {
            return;
        };
        let now = Instant::now();
        let mut holds = self.meter_holds.borrow_mut();
        // Meter entries follow the plan, which lists audible tracks in order.
        let audible: Vec<TrackId> = prism_playback::audible_tracks(project, sequence)
            .map(|track| track.id)
            .collect();
        let peak_of = |track_id: TrackId| -> f32 {
            snapshot
                .as_ref()
                .and_then(|snapshot| {
                    let index = audible.iter().position(|id| *id == track_id)?;
                    snapshot.tracks.get(index)
                })
                .map_or(0.0, |levels| levels.peak_left.max(levels.peak_right))
        };
        if let Some(snapshot) = snapshot.as_ref() {
            track_loudness::store(ui, project, snapshot, &audible);
        }
        let mixer = ui.get_mixer_tracks();
        for (row, track) in sequence.tracks.iter().enumerate() {
            if track.kind != TrackKind::Audio {
                continue;
            }
            let peak = peak_of(track.id);
            let held_peak = holds.tracks.entry(track.id).or_default().update(peak, now);
            let (level, hold) = (meter_position(peak), meter_position(held_peak));
            set_track_levels(ui, row, level, hold);
            let mixer_row = (0..mixer.row_count()).find(|index| {
                mixer
                    .row_data(*index)
                    .is_some_and(|item| usize::try_from(item.track_index).ok() == Some(row))
            });
            let loudness = ui.track_loudness(track.id);
            if let Some(index) = mixer_row
                && let Some(item) = mixer.row_data(index)
                && ((item.level - level).abs() + (item.hold - hold).abs() > 1e-4
                    || item.loudness != loudness)
            {
                mixer.set_row_data(
                    index,
                    MixerTrackItem {
                        level,
                        hold,
                        loudness,
                        clipped: item.clipped || held_peak >= 1.0,
                        ..item
                    },
                );
            }
        }
        let master_peak = snapshot.as_ref().map_or(0.0, |snapshot| {
            snapshot.master.peak_left.max(snapshot.master.peak_right)
        });
        let master_held = holds.master.update(master_peak, now);
        ui.set_master_level(meter_position(master_peak));
        ui.set_master_hold(meter_position(master_held));
        // Left and right separately, for the Audio Meters panel.
        let (left, right) = snapshot.as_ref().map_or((0.0, 0.0), |snapshot| {
            (snapshot.master.peak_left, snapshot.master.peak_right)
        });
        let (left_held, right_held) = (
            holds.master_left.update(left, now),
            holds.master_right.update(right, now),
        );
        ui.set_master_level_left(meter_position(left));
        ui.set_master_level_right(meter_position(right));
        ui.set_master_hold_left(meter_position(left_held));
        ui.set_master_hold_right(meter_position(right_held));
        ui.set_master_clipped_channels(latch_master_clips(
            ui.master_clipped_channels(),
            [left, right],
        ));
        // Loudness stays at the last playback's values once it stops.
        if let Some(snapshot) = snapshot.as_ref() {
            track_loudness::show(ui, Some(snapshot.frame));
        }
    }

    /// Starts the Mixer's loudness readings again, playing or not.
    pub(super) fn reset_loudness(&self, ui: &PrismStudio) {
        if let Some(playback) = self.mix_playback.borrow().as_ref() {
            playback.reset_loudness();
        }
        ui.set_mix_loudness(prism_audio::LoudnessLevels::default());
        if let Some(project) = self.project.borrow().as_ref() {
            for (_, track) in audio_tracks(project) {
                ui.set_track_loudness(track.id, prism_audio::LoudnessLevels::default());
            }
            apply_mixer(ui, project);
        }
        track_loudness::show(ui, None);
        ui.clear_master_loudness_history();
    }

    /// Creates the lowest free submix bus and routes the track at `row` to
    /// it as one undoable edit.
    fn create_submix_for_track(&self, ui: &PrismStudio, row: i32) -> Result<(), String> {
        let (sequence_id, track_id, submix_id) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            let tracks = audio_tracks(project);
            let track = tracks
                .get(usize::try_from(row).map_err(|error| error.to_string())?)
                .map(|(_, track)| track)
                .ok_or("Audio track unavailable")?;
            let submix_id = (1..=8)
                .find(|id| !project.audio().submixes.contains_key(id))
                .ok_or("All eight submix buses are in use")?;
            (sequence_id, track.id, submix_id)
        };
        self.commit_commands(
            ui,
            vec![
                Command::Audio(AudioCommand::CreateSubmix {
                    sequence_id,
                    submix_id,
                }),
                Command::Audio(AudioCommand::SetTrackSubmix {
                    sequence_id,
                    track_id,
                    submix_id: Some(submix_id),
                }),
            ],
            &format!("Create Submix {submix_id}"),
        )
    }

    /// Mixer actions that are not a single command: fader rides, record
    /// arm and Record, and new submixes. `None` leaves the action to
    /// [`Self::mixer_action`].
    fn mixer_special_action(
        &self,
        ui: &PrismStudio,
        row: i32,
        action: &str,
        value: &str,
    ) -> Option<Result<(), String>> {
        let fader = matches!(action, "touch" | "gain-live" | "release");
        if row >= 0 && (fader || matches!(action, "gain" | "gain-step")) && self.playing.get() {
            match self.drive_automation(row, action, value) {
                Ok(true) => return Some(Ok(())),
                Ok(false) => {}
                Err(error) => return Some(Err(error)),
            }
        }
        if fader {
            // Without a recording pass, only the let-go gain is an edit.
            return Some(if action == "release" && !value.is_empty() {
                self.mixer_action(ui, row, "gain", value)
            } else {
                Ok(())
            });
        }
        match (row, action) {
            (-1, "record") => Some(self.toggle_input_recording(ui)),
            (_, "arm") => Some(self.toggle_record_arm(ui, row)),
            (_, "submix-create") => Some(self.create_submix_for_track(ui, row)),
            (_, "loudness-source") => Some(self.choose_loudness_source(ui, row)),
            (_, "loudness-match") => Some(self.match_track_loudness(ui, row, value)),
            (_, "insert-plugin") => Some(self.add_plugin_insert(ui, row, value)),
            _ => None,
        }
    }

    /// Applies a Mixer edit: `row` indexes the mixer strips, -1 is master.
    pub(super) fn mixer_action(
        &self,
        ui: &PrismStudio,
        row: i32,
        action: &str,
        value: &str,
    ) -> Result<(), String> {
        if let Some(result) = self.mixer_special_action(ui, row, action, value) {
            return result;
        }
        let (command, label) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id: SequenceId = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            if row < 0 {
                let current = project.master_gain(sequence_id);
                let gain = step_or_parse_gain(current, action, value)?;
                (
                    Command::Audio(AudioCommand::SetMasterGain { sequence_id, gain }),
                    "Master gain",
                )
            } else {
                let tracks = audio_tracks(project);
                let (_, track) = tracks
                    .get(usize::try_from(row).map_err(|error| error.to_string())?)
                    .ok_or("Audio track unavailable")?;
                let track_id = track.id;
                let controls = project.track_audio(track_id);
                match action {
                    action if inserts::is_insert_action(action) => {
                        inserts::insert_command(project, sequence_id, track_id, action, value)?
                    }
                    "clear-automation" | "automation-mode" | "submix-route" | "submix-gain"
                    | "submix-pan" => {
                        routing_command(project, sequence_id, track_id, action, value)?
                    }
                    "mute" => (
                        Command::SetTrackMuted {
                            sequence_id,
                            track_id,
                            muted: !track.muted,
                        },
                        "Track mute",
                    ),
                    "solo" => (
                        Command::Audio(AudioCommand::SetTrackSolo {
                            sequence_id,
                            track_id,
                            solo: !controls.solo,
                        }),
                        "Track solo",
                    ),
                    "stereo-width" | "polarity" | "limiter" => {
                        track_effect_command(sequence_id, track_id, controls, action, value)?
                    }
                    "voice" | "duck" | "duck-depth" | "duck-threshold" | "duck-fade" => {
                        ducking_command(sequence_id, track_id, controls, action, value)?
                    }
                    "pan" | "pan-step" => {
                        let pan = if action == "pan" {
                            parse_pan(value)?
                        } else {
                            let step: f32 = value.parse().map_err(|_| "Invalid pan step")?;
                            ((controls.pan + step) * 10.0).round().clamp(-10.0, 10.0) / 10.0
                        };
                        (
                            Command::Audio(AudioCommand::SetTrackPan {
                                sequence_id,
                                track_id,
                                pan,
                            }),
                            "Track pan",
                        )
                    }
                    _ => {
                        let gain = step_or_parse_gain(controls.gain, action, value)?;
                        (
                            Command::Audio(AudioCommand::SetTrackGain {
                                sequence_id,
                                track_id,
                                gain,
                            }),
                            "Track gain",
                        )
                    }
                }
            }
        };
        self.commit(ui, command, label)
    }

    /// Fills the inspector's fade fields for the selected audio clip.
    pub(super) fn show_clip_fades(
        ui: &PrismStudio,
        project: &Project,
        clip_id: prism_core::ClipId,
    ) {
        let fades = project.clip_fades(clip_id);
        ui.set_clip_fade_in(timing_text(fades.fade_in));
        ui.set_clip_fade_out(timing_text(fades.fade_out));
    }

    /// Updates one transition edge while preserving the opposite fade.
    pub(super) fn change_audio_transition(
        &self,
        ui: &PrismStudio,
        index: i32,
        fade_out: bool,
        edit: FadeEdit,
    ) -> Result<(), String> {
        let (sequence_id, selected, fade_in, fade_out_duration) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let selected =
                super::selection::clip_at(project, index).ok_or("Select an audio clip first")?;
            let clip = sequence
                .tracks
                .iter()
                .find(|track| track.id == selected.track_id && track.kind == TrackKind::Audio)
                .and_then(|track| track.clips.iter().find(|clip| clip.id == selected.clip_id))
                .ok_or("Select an audio clip first")?;
            let duration = clip
                .timeline_duration()
                .map_err(|error| error.to_string())?;
            let fades = project.clip_fades(clip.id);
            let opposite = if fade_out {
                fades.fade_in
            } else {
                fades.fade_out
            };
            let edge_duration = match edit {
                FadeEdit::Apply => {
                    let (start, end) = audio_transition_fades(duration, fades, fade_out)?;
                    if fade_out { end } else { start }
                }
                FadeEdit::Remove => prism_timeline::RationalTime::ZERO,
                FadeEdit::Resize(ratio) => {
                    if !ratio.is_finite() {
                        return Err("Invalid audio fade duration".to_owned());
                    }
                    let available = duration
                        .checked_sub(opposite)
                        .map_err(|error| error.to_string())?;
                    self.quantize_to_frame(
                        duration.as_seconds_f64() * f64::from(ratio.clamp(0.0, 1.0)),
                    )
                    .min(available)
                }
            };
            let (fade_in, fade_out_duration) = if fade_out {
                (opposite, edge_duration)
            } else {
                (edge_duration, opposite)
            };
            if (fade_in, fade_out_duration) == (fades.fade_in, fades.fade_out) {
                return Ok(());
            }
            (sequence.id, selected, fade_in, fade_out_duration)
        };
        self.commit(
            ui,
            Command::Audio(AudioCommand::SetClipFades {
                sequence_id,
                track_id: selected.track_id,
                clip_id: selected.clip_id,
                fade_in,
                fade_out: fade_out_duration,
            }),
            match (edit, fade_out) {
                (FadeEdit::Apply, false) => "Apply audio fade in",
                (FadeEdit::Apply, true) => "Apply audio fade out",
                (FadeEdit::Remove, false) => "Remove audio fade in",
                (FadeEdit::Remove, true) => "Remove audio fade out",
                (FadeEdit::Resize(_), false) => "Resize audio fade in",
                (FadeEdit::Resize(_), true) => "Resize audio fade out",
            },
        )
    }

    /// Applies the inspector's fade fields to the selected audio clip.
    pub(super) fn apply_clip_fades(&self, ui: &PrismStudio) -> Result<(), String> {
        let fade_in = parse_timing(&ui.get_clip_fade_in())?;
        let fade_out = parse_timing(&ui.get_clip_fade_out())?;
        let command = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or("Open a sequence first")?;
            let index = usize::try_from(ui.get_selected_clip_index())
                .map_err(|_| "Select an audio clip first")?;
            let (track_id, clip_id) = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip.id)))
                .nth(index)
                .ok_or("Selected clip is no longer available")?;
            Command::Audio(AudioCommand::SetClipFades {
                sequence_id: sequence.id,
                track_id,
                clip_id,
                fade_in,
                fade_out,
            })
        };
        self.commit(ui, command, "Clip fades")
    }
}

fn audio_transition_fades(
    duration: prism_timeline::RationalTime,
    fades: prism_project::ClipFades,
    fade_out: bool,
) -> Result<(prism_timeline::RationalTime, prism_timeline::RationalTime), String> {
    let opposite = if fade_out {
        fades.fade_in
    } else {
        fades.fade_out
    };
    let available = duration
        .checked_sub(opposite)
        .map_err(|error| error.to_string())?;
    if !available.is_positive() {
        return Err("Shorten the opposite fade to make room for this transition".to_owned());
    }
    let half_second = prism_timeline::RationalTime::new(1, 2).map_err(|error| error.to_string())?;
    let fade = available.min(half_second);
    Ok(if fade_out {
        (opposite, fade)
    } else {
        (fade, opposite)
    })
}

fn step_or_parse_gain(current: f32, action: &str, value: &str) -> Result<f32, String> {
    if action == "gain-step" {
        let step: f32 = value.parse().map_err(|_| "Invalid gain step")?;
        // From silence, the first step up lands on -60 dB.
        let db = if current <= 0.0 {
            METER_FLOOR_DB
        } else {
            20.0 * current.log10()
        };
        let db = (db + step).round();
        if db <= METER_FLOOR_DB - 1.0 {
            return Ok(0.0);
        }
        return Ok(10_f32.powf(db / 20.0).min(MAX_AUDIO_GAIN));
    }
    parse_gain_db(value)
}

#[cfg(test)]
mod tests {
    use super::{
        gain_db_text, loudness_text, meter_position, pan_text, parse_gain_db, parse_pan,
        range_text, step_or_parse_gain, target_gap, true_peak_text,
    };

    #[test]
    fn the_range_reads_once_there_is_loudness() {
        assert_eq!(range_text(6.25, -18.0), "6.2 LU");
        assert_eq!(range_text(0.0, f32::NEG_INFINITY), "—");
        assert_eq!(true_peak_text(-3.04, -1.0), ("-3.0".to_owned(), false));
        assert_eq!(true_peak_text(-0.5, -1.0), ("-0.5".to_owned(), true));
        assert_eq!(true_peak_text(0.4, 0.0), ("0.4".to_owned(), true));
        assert_eq!(
            true_peak_text(f32::NEG_INFINITY, -1.0),
            ("—".to_owned(), false)
        );
    }

    #[test]
    fn the_gap_to_the_target_reads_on_target_within_one_lu() {
        assert_eq!(
            target_gap(-14.6, -14.0),
            Some(("On target".to_owned(), true))
        );
        assert_eq!(
            target_gap(-11.7, -14.0),
            Some(("+2.3 LU".to_owned(), false))
        );
        assert_eq!(
            target_gap(-30.0, -23.0),
            Some(("-7.0 LU".to_owned(), false))
        );
        assert_eq!(target_gap(f32::NEG_INFINITY, -14.0), None);
    }

    #[test]
    fn loudness_reads_to_a_tenth_and_dashes_below_the_gate() {
        assert_eq!(loudness_text(-14.04), "-14.0");
        assert_eq!(loudness_text(-70.0), "-70.0");
        assert_eq!(loudness_text(-70.1), "—");
        assert_eq!(loudness_text(f32::NEG_INFINITY), "—");
    }

    #[test]
    fn gain_and_pan_text_round_trip() -> Result<(), String> {
        assert_eq!(gain_db_text(1.0), "+0.0 dB");
        assert_eq!(gain_db_text(0.0), "−∞ dB");
        assert!((parse_gain_db("-6.0206")? - 0.5).abs() < 1e-4);
        assert!((parse_gain_db("+12 dB")? - 3.981).abs() < 1e-3);
        assert!(parse_gain_db("+13").is_err());
        assert!(parse_gain_db("loud").is_err());
        assert_eq!(parse_gain_db("−∞")?.to_bits(), 0.0_f32.to_bits());
        assert_eq!(pan_text(0.0), "C");
        assert_eq!(pan_text(-0.35), "L35");
        assert_eq!(pan_text(1.0), "R100");
        assert!((parse_pan("l50")? + 0.5).abs() < 1e-6);
        assert!((parse_pan("R100")? - 1.0).abs() < 1e-6);
        assert!((parse_pan("0.25")? - 0.25).abs() < 1e-6);
        assert!(parse_pan("R150").is_err());
        Ok(())
    }

    #[test]
    fn gain_steps_are_whole_decibels_and_reach_silence() -> Result<(), String> {
        let up = step_or_parse_gain(1.0, "gain-step", "1")?;
        assert!((20.0 * up.log10() - 1.0).abs() < 1e-4);
        assert!(
            (step_or_parse_gain(0.0, "gain-step", "1")? - 10_f32.powf(-59.0 / 20.0)).abs() < 1e-6
        );
        let floor = 10_f32.powf(-60.0 / 20.0);
        assert_eq!(
            step_or_parse_gain(floor, "gain-step", "-1")?.to_bits(),
            0.0_f32.to_bits()
        );
        assert!(step_or_parse_gain(3.9, "gain-step", "1")? <= 4.0);
        Ok(())
    }

    #[test]
    fn audio_transition_respects_short_clips_and_the_other_edge() -> Result<(), String> {
        use prism_project::ClipFades;
        use prism_timeline::RationalTime;
        let time = |numerator| RationalTime::new(numerator, 4).map_err(|error| error.to_string());
        let fades = ClipFades {
            fade_in: time(3)?,
            fade_out: RationalTime::ZERO,
        };
        assert_eq!(
            super::audio_transition_fades(time(4)?, fades, true)?,
            (time(3)?, time(1)?)
        );
        assert_eq!(
            super::audio_transition_fades(time(4)?, fades, false)?,
            (time(2)?, RationalTime::ZERO)
        );
        assert!(super::audio_transition_fades(time(3)?, fades, true).is_err());
        Ok(())
    }

    #[test]
    fn master_clipping_latches_each_channel_independently() {
        use super::latch_master_clips;

        let left = latch_master_clips([false; 2], [1.0, 0.99]);
        assert_eq!(left, [true, false]);
        assert_eq!(latch_master_clips(left, [0.0, 0.0]), left);
        assert_eq!(latch_master_clips(left, [0.5, 1.1]), [true, true]);
        assert_eq!(latch_master_clips([false, true], [0.5, 0.0]), [false, true]);
    }

    #[test]
    fn meter_maps_minus_sixty_to_zero_decibels() {
        assert!(meter_position(0.0).abs() < f32::EPSILON);
        assert!((meter_position(1.0) - 1.0).abs() < 1e-6);
        assert!(
            (meter_position(0.001) - 0.0).abs() < 1e-4,
            "-60 dBFS is the floor"
        );
        assert!(
            (meter_position(0.031_622_8) - 0.5).abs() < 1e-3,
            "-30 dBFS is mid-scale"
        );
    }
}

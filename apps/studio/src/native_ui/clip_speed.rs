//! Clip speed in Studio: the Rate Stretch tool and Clip › Speed/Duration.
//!
//! Both keep the clip's source range and change its speed, so the clip lasts
//! `source_duration / speed` on the timeline. Linked partners change with it
//! in the engine, so picture and sound stay in sync.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Clip, FrameSampling, NORMAL_SPEED, Project, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// How long `source` lasts on the timeline played at `speed`.
pub(super) fn timeline_length(
    source: RationalTime,
    speed: RationalTime,
) -> Result<RationalTime, String> {
    if speed == NORMAL_SPEED {
        return Ok(source);
    }
    source
        .checked_mul_ratio(NORMAL_SPEED, speed)
        .map_err(|error| error.to_string())
}

/// A speed as a percentage with at most two decimals: "50%", "147.62%".
pub(super) fn percent_text(speed: RationalTime) -> String {
    let text = format!("{:.2}", speed.as_seconds_f64() * 100.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}%")
}

/// Parses "50", "50%" or "33.33" into an exact speed, to a hundredth of a
/// percent, inside the allowed 10% to 1000%.
pub(super) fn parse_percent(text: &str) -> Result<RationalTime, String> {
    let text = text.trim().trim_end_matches('%').trim();
    let invalid = || format!("Type a speed from 10% to 1000%, not \"{text}\"");
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() && fraction.is_empty()
        || fraction.len() > 2
        || !whole
            .chars()
            .chain(fraction.chars())
            .all(|c| c.is_ascii_digit())
    {
        return Err(invalid());
    }
    let hundredths = format!("{whole}{fraction:0<2}")
        .parse::<i64>()
        .map_err(|_| invalid())?;
    // Hundredths of a percent: 10_000 is 100%, a speed of 1.
    let speed = RationalTime::new(hundredths, 10_000).map_err(|_| invalid())?;
    if !Clip::is_valid_speed(speed) {
        return Err(invalid());
    }
    Ok(speed)
}

/// The clip at timeline `index` with its sequence and track.
pub(super) struct Selected<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) track_id: TrackId,
    pub(super) video: bool,
    pub(super) clip: &'a Clip,
}

pub(super) fn selected(project: &Project, index: i32) -> Result<Selected<'_>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let position = usize::try_from(index).map_err(|_| "Select a clip first")?;
    let (track, clip) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .nth(position)
        .ok_or("Select a clip first")?;
    if track.locked {
        return Err("The clip's track is locked".to_owned());
    }
    Ok(Selected {
        sequence_id: sequence.id,
        track_id: track.id,
        video: track.kind == TrackKind::Video,
        clip,
    })
}

impl Selected<'_> {
    fn speed_commands(&self, speed: RationalTime) -> Vec<Command> {
        vec![Command::SetClipSpeed {
            sequence_id: self.sequence_id,
            track_id: self.track_id,
            clip_id: self.clip.id,
            speed,
        }]
    }

    /// The clip, for a move; the engine adds linked peers.
    fn refs(&self) -> Vec<ClipRef> {
        vec![ClipRef {
            track_id: self.track_id,
            clip_id: self.clip.id,
        }]
    }
}

fn out_of_range(speed: RationalTime) -> String {
    format!(
        "That would play the clip at {}; clip speed must be from 10% to 1000%",
        percent_text(speed)
    )
}

/// Commands that play clip `index` at `speed`, keeping its start and source
/// range. With `ripple`, clips on unlocked tracks that start at or after the
/// clip's old end move by the change in its length, with markers and titles
/// there, so nothing overlaps and no gap opens; without it, a clip in the way
/// refuses the change.
pub(super) fn speed_commands(
    project: &Project,
    index: i32,
    speed: RationalTime,
    ripple: bool,
) -> Result<Vec<Command>, String> {
    if !Clip::is_valid_speed(speed) {
        return Err(out_of_range(speed));
    }
    let target = selected(project, index)?;
    if speed == target.clip.speed {
        return Ok(Vec::new());
    }
    let retime = target.speed_commands(speed);
    if !ripple {
        return Ok(retime);
    }
    let old_end = target.clip.timeline_end().map_err(|e| e.to_string())?;
    let new_end = target
        .clip
        .timeline_start
        .checked_add(timeline_length(target.clip.source_duration, speed)?)
        .map_err(|e| e.to_string())?;
    let delta = new_end.checked_sub(old_end).map_err(|e| e.to_string())?;
    if delta.is_zero() {
        return Ok(retime);
    }
    let trailing = trailing_clips(project, &target, old_end);
    let shift = (!trailing.is_empty()).then_some(Command::MoveClips {
        sequence_id: target.sequence_id,
        clips: trailing,
        delta,
    });
    // Make room before lengthening; close up after shortening.
    let mut commands: Vec<Command> = if delta.is_positive() {
        shift.into_iter().chain(retime).collect()
    } else {
        retime.into_iter().chain(shift).collect()
    };
    commands.extend(later_marks(project, target.sequence_id, old_end, delta)?);
    Ok(commands)
}

/// Commands that move markers and titles starting at or after `end` by
/// `delta`, as the Ripple Edit tool does. A marker moves by being removed
/// and added again with the same identifier and label.
fn later_marks(
    project: &Project,
    sequence_id: SequenceId,
    end: RationalTime,
    delta: RationalTime,
) -> Result<Vec<Command>, String> {
    let Some(sequence) = project.sequences.get(&sequence_id) else {
        return Ok(Vec::new());
    };
    let moved = |time: RationalTime| time.checked_add(delta).map_err(|e| e.to_string());
    let mut commands = Vec::new();
    for marker in sequence.markers.iter().filter(|marker| marker.time >= end) {
        commands.push(Command::DeleteMarker {
            sequence_id,
            marker_id: marker.id,
        });
        commands.push(Command::AddMarker {
            sequence_id,
            id: marker.id,
            time: moved(marker.time)?,
            label: marker.label.clone(),
        });
    }
    for title in sequence.titles.iter().filter(|title| title.start >= end) {
        let mut title = title.clone();
        title.start = moved(title.start)?;
        commands.push(Command::UpdateTitle { sequence_id, title });
    }
    Ok(commands)
}

/// Clips starting at or after `end` on the tracks a ripple shifts (the
/// clip's own and its partners' tracks, plus unlocked, sync-locked ones),
/// other than the target and its linked partners.
fn trailing_clips(project: &Project, target: &Selected<'_>, end: RationalTime) -> Vec<ClipRef> {
    let Some(sequence) = project.sequences.get(&target.sequence_id) else {
        return Vec::new();
    };
    let mut own: BTreeSet<ClipId> = target.refs().iter().map(|r| r.clip_id).collect();
    if let Some(link) = project
        .link_of_clip(target.clip.id)
        .filter(|_| !super::one_side::active())
    {
        own.extend(link.clips.iter().copied());
    }
    let edited: BTreeSet<TrackId> = sequence
        .tracks
        .iter()
        .filter(|track| track.clips.iter().any(|clip| own.contains(&clip.id)))
        .map(|track| track.id)
        .collect();
    let tracks = prism_commands::ripple_tracks(project, target.sequence_id, &edited);
    sequence
        .tracks
        .iter()
        .filter(|track| tracks.contains(&track.id))
        .flat_map(|track| {
            track
                .clips
                .iter()
                .filter(|clip| clip.timeline_start >= end && !own.contains(&clip.id))
                .map(|clip| ClipRef {
                    track_id: track.id,
                    clip_id: clip.id,
                })
        })
        .collect()
}

/// Commands for a Rate Stretch drag of clip `index`: the dragged edge moves
/// by `delta` on the timeline and the speed changes so the same source range
/// fills the new length. Dragging the start moves the clip's start; dragging
/// the end keeps it. Later clips stay where they are, so a stretch into the
/// next clip is refused like a trim.
pub(super) fn rate_stretch_commands(
    project: &Project,
    index: i32,
    start_edge: bool,
    delta: RationalTime,
) -> Result<Vec<Command>, String> {
    let target = selected(project, index)?;
    let length = target.clip.timeline_duration().map_err(|e| e.to_string())?;
    let new_length = if start_edge {
        length.checked_sub(delta)
    } else {
        length.checked_add(delta)
    }
    .map_err(|e| e.to_string())?;
    if !new_length.is_positive() {
        return Err("Rate Stretch needs the clip to keep some length".to_owned());
    }
    let speed = target
        .clip
        .source_duration
        .checked_mul_ratio(NORMAL_SPEED, new_length)
        .map_err(|e| e.to_string())?;
    if !Clip::is_valid_speed(speed) {
        return Err(out_of_range(speed));
    }
    let retime = target.speed_commands(speed);
    if !start_edge {
        return Ok(retime);
    }
    if target
        .clip
        .timeline_start
        .checked_add(delta)
        .map_err(|e| e.to_string())?
        .is_negative()
    {
        return Err("A clip cannot start before the sequence start".to_owned());
    }
    let shift = Command::MoveClips {
        sequence_id: target.sequence_id,
        clips: target.refs(),
        delta,
    };
    // The end stays put: lengthen after moving the start earlier, and
    // shorten before moving it later, so the clip never covers a neighbour.
    Ok(if delta.is_negative() {
        std::iter::once(shift).chain(retime).collect()
    } else {
        retime.into_iter().chain(std::iter::once(shift)).collect()
    })
}

/// The command that sets clip `index`'s frame sampling to `sampling`, if
/// that changes it (#565). Audio clips have none.
pub(super) fn sampling_command(
    project: &Project,
    index: i32,
    sampling: FrameSampling,
) -> Result<Option<Command>, String> {
    let target = selected(project, index)?;
    if !target.video || project.clip_frame_sampling(target.clip.id) == sampling {
        return Ok(None);
    }
    Ok(Some(Command::SetClipFrameSampling {
        sequence_id: target.sequence_id,
        track_id: target.track_id,
        clip_id: target.clip.id,
        sampling,
    }))
}

/// The inspector's Speed line: "200% · 2 s on the timeline".
/// The audio clips whose pitch clip `index`'s Maintain Audio Pitch sets
/// (#572): an audio clip itself, or a video clip's linked audio.
fn pitch_targets(project: &Project, index: i32) -> Result<Vec<(TrackId, &Clip)>, String> {
    let target = selected(project, index)?;
    if !target.video {
        return Ok(vec![(target.track_id, target.clip)]);
    }
    let sequence = project
        .sequences
        .get(&target.sequence_id)
        .ok_or("Open a sequence first")?;
    Ok(
        super::link_edits::linked_peers(project, sequence, target.clip.id)
            .into_iter()
            .filter(|(track_id, _)| {
                sequence
                    .tracks
                    .iter()
                    .any(|track| track.id == *track_id && track.kind == TrackKind::Audio)
            })
            .collect(),
    )
}

/// The commands that set Maintain Audio Pitch on clip `index`'s audio, for
/// each clip it changes.
pub(super) fn pitch_commands(
    project: &Project,
    index: i32,
    maintain: bool,
) -> Result<Vec<Command>, String> {
    let sequence_id = selected(project, index)?.sequence_id;
    Ok(pitch_targets(project, index)?
        .into_iter()
        .filter(|(_, clip)| project.clip_maintains_pitch(clip.id) != maintain)
        .map(|(track_id, clip)| Command::SetClipMaintainPitch {
            sequence_id,
            track_id,
            clip_id: clip.id,
            maintain,
        })
        .collect())
}

pub(super) fn speed_summary(clip: &Clip) -> String {
    let length = clip.timeline_duration().map_or_else(
        |_| "?".to_owned(),
        |length| super::timing_text(length).into(),
    );
    format!("{} · {length} s on the timeline", percent_text(clip.speed))
}

/// The clip at timeline `index`.
pub(super) fn clip_at(project: &Project, index: i32) -> Option<&Clip> {
    project
        .active_sequence()?
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .nth(usize::try_from(index).ok()?)
}

impl NativeExportRuntime {
    /// Clip › Speed/Duration: fills the dialog from the selected clip.
    pub(super) fn open_speed_dialog(&self, ui: &PrismStudio) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Select a clip first")?;
        let target = selected(project, ui.get_selected_clip_index())?;
        let clip = target.clip;
        let length = clip.timeline_duration().map_err(|e| e.to_string())?;
        ui.set_speed_dialog_video(target.video);
        ui.set_speed_dialog_sampling(project.clip_frame_sampling(clip.id).name().into());
        let audio = pitch_targets(project, ui.get_selected_clip_index())?;
        ui.set_speed_dialog_audio(!audio.is_empty());
        ui.set_speed_dialog_pitch(
            audio
                .iter()
                .all(|(_, clip)| project.clip_maintains_pitch(clip.id)),
        );
        ui.set_speed_dialog_speed(percent_text(clip.speed).into());
        ui.set_speed_dialog_duration(super::timing_text(length));
        ui.set_speed_dialog_by_duration(false);
        ui.set_speed_dialog_detail(
            format!(
                "Plays {} of footage. Type a speed, or the length it should last \
                 (seconds, or a fraction such as 3/2). Without ripple, a clip in \
                 the way stops a longer clip.",
                self.display_timecode(clip.source_duration)
            )
            .into(),
        );
        ui.set_speed_dialog_open(true);
        Ok(())
    }

    /// Applies the Speed/Duration dialog; it stays open when the change is
    /// refused, so the value can be corrected.
    pub(super) fn apply_speed_dialog(&self, ui: &PrismStudio) -> Result<(), String> {
        let index = ui.get_selected_clip_index();
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let clip = clip_at(project, index).ok_or("Select a clip first")?;
            let speed = if ui.get_speed_dialog_by_duration() {
                let length = super::parse_timing(ui.get_speed_dialog_duration().as_str())?;
                if !length.is_positive() {
                    return Err("Duration must be greater than zero".to_owned());
                }
                clip.source_duration
                    .checked_mul_ratio(NORMAL_SPEED, length)
                    .map_err(|e| e.to_string())?
            } else {
                parse_percent(ui.get_speed_dialog_speed().as_str())?
            };
            let sampling = FrameSampling::from_name(ui.get_speed_dialog_sampling().as_str())
                .unwrap_or_default();
            // One edit: the speed and how its frames are made.
            let mut commands = speed_commands(project, index, speed, ui.get_speed_dialog_ripple())?;
            commands.extend(sampling_command(project, index, sampling)?);
            commands.extend(pitch_commands(project, index, ui.get_speed_dialog_pitch())?);
            commands
        };
        if !commands.is_empty() {
            self.commit_commands(ui, commands, "Change clip speed")?;
        }
        ui.set_speed_dialog_open(false);
        self.report_speed(ui, index);
        Ok(())
    }

    /// A Rate Stretch drag of clip `index`'s start or end by `delta`.
    pub(super) fn rate_stretch(
        &self,
        ui: &PrismStudio,
        index: i32,
        start_edge: bool,
        delta: RationalTime,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            rate_stretch_commands(project, index, start_edge, delta)?
        };
        self.commit_commands(ui, commands, "Rate Stretch")?;
        self.report_speed(ui, index);
        Ok(())
    }

    fn report_speed(&self, ui: &PrismStudio, index: i32) {
        let project = self.project.borrow();
        if let Some(clip) = project.as_ref().and_then(|p| clip_at(p, index)) {
            ui.set_feedback(format!("Clip speed {}", speed_summary(clip)).into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(value: i64, timescale: u32) -> RationalTime {
        RationalTime::new(value, timescale).unwrap_or(RationalTime::ZERO)
    }

    #[test]
    fn percentages_parse_exactly_and_print_without_trailing_zeros() {
        assert_eq!(parse_percent("50"), Ok(r(1, 2)));
        assert_eq!(parse_percent(" 200% "), Ok(r(2, 1)));
        assert_eq!(parse_percent("33.33"), Ok(r(3_333, 10_000)));
        assert_eq!(parse_percent("10"), Ok(r(1, 10)));
        assert_eq!(parse_percent("1000"), Ok(r(10, 1)));
        for bad in ["", "9.99", "1000.01", "abc", "-50", "1.234", "."] {
            assert!(parse_percent(bad).is_err(), "{bad:?} is refused");
        }
        assert_eq!(percent_text(r(1, 2)), "50%");
        assert_eq!(percent_text(r(2, 1)), "200%");
        assert_eq!(percent_text(r(3_333, 10_000)), "33.33%");
        assert_eq!(percent_text(r(20, 21)), "95.24%");
    }

    #[test]
    fn timeline_length_divides_the_source_by_the_speed() {
        assert_eq!(timeline_length(r(4, 1), r(2, 1)), Ok(r(2, 1)));
        assert_eq!(timeline_length(r(3, 1), r(1, 2)), Ok(r(6, 1)));
        assert_eq!(timeline_length(r(3, 1), NORMAL_SPEED), Ok(r(3, 1)));
    }
}

#[cfg(test)]
#[path = "clip_pitch_tests.rs"]
mod pitch_tests;

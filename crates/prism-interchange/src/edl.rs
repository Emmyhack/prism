//! CMX 3600 edit decision lists (`.edl`), export only: one video track,
//! for conform and grading tools.
//!
//! Every event uses reel `AX` with `* FROM CLIP NAME:` and
//! `* SOURCE FILE:` comments naming the file, as other editors write them.
//! The record side starts at 01:00:00:00. A dissolve in an EDL begins at
//! its cut, so a dissolve that starts before Prism's cut moves the cut
//! there; the incoming clip shows its media from that earlier point.
//! Speed and frame holds are `M2` lines and sequence markers `* LOC:`
//! comments. A drop-frame sequence is written `FCM: DROP FRAME` with
//! drop-frame timecode (`HH:MM:SS;FF`) throughout.

use crate::model::{Clip, Item, Marker, Timeline, Track};
use crate::{InterchangeError, Report};
use prism_project::{MarkerColor, TrackKind};
use prism_timeline::RationalTime;
use std::fmt::Write as _;

/// The record side starts at one hour, as is usual.
const RECORD_START_SECONDS: i64 = 3600;

/// `timeline`'s first video track as a CMX 3600 EDL, and what it leaves
/// out.
///
/// # Errors
///
/// Returns [`InterchangeError::Time`] for a time out of range.
pub fn write_edl(timeline: &Timeline) -> Result<(String, Report), InterchangeError> {
    let mut report = Report::default();
    let mut videos = timeline
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Video);
    let enabled = videos.next().map(without_disabled);
    let track = enabled.as_ref().map(|(track, _)| track);
    report.count(
        enabled.as_ref().map_or(0, |(_, disabled)| *disabled),
        "disabled clip was",
        "disabled clips were",
        "left out as black: an EDL cannot switch a clip off",
    );
    report.count(
        videos.count(),
        "other video track was",
        "other video tracks were",
        "left out: an EDL holds one",
    );
    report.count(
        timeline
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .count(),
        "audio track was",
        "audio tracks were",
        "left out: export the sound separately",
    );
    let clock = Clock::new(timeline.frame_rate, timeline.drop_frame)?;
    let mut writer = Writer {
        clock,
        text: String::new(),
        event: 0,
        rounded: false,
        clip_markers: 0,
    };
    let _ = writeln!(writer.text, "TITLE: {}", title(&timeline.name));
    writer
        .text
        .push_str(if writer.clock.timecode.is_drop_frame() {
            "FCM: DROP FRAME\n\n"
        } else {
            "FCM: NON-DROP FRAME\n\n"
        });
    let markers = match track {
        Some(track) => writer.track(track, &timeline.markers)?,
        None => timeline.markers.len(),
    };
    report.count(
        writer.clip_markers,
        "marker on a clip's media was",
        "markers on clips' media were",
        "left out",
    );
    report.count(
        markers,
        "sequence marker outside every clip was",
        "sequence markers outside every clip were",
        "left out",
    );
    if writer.rounded {
        report.note("Times between frames were rounded to the nearest frame");
    }
    Ok((writer.text, report))
}

/// `track` with its disabled clips made gaps and the transitions touching
/// them dropped, and how many clips that was (#684).
fn without_disabled(track: &Track) -> (Track, usize) {
    let items = &track.items;
    let off = |index: Option<usize>| {
        index
            .and_then(|index| items.get(index))
            .is_some_and(|item| matches!(item, Item::Clip(clip) if !clip.enabled))
    };
    let mut kept = Vec::with_capacity(items.len());
    let mut disabled = 0;
    for (index, item) in items.iter().enumerate() {
        match item {
            Item::Clip(clip) if !clip.enabled => {
                disabled += 1;
                kept.push(Item::Gap(clip.duration));
            }
            Item::Transition(_) if off(index.checked_sub(1)) || off(Some(index + 1)) => {}
            _ => kept.push(item.clone()),
        }
    }
    let mut track = track.clone();
    track.items = kept;
    (track, disabled)
}

/// An EDL title: one line, at most 70 characters.
fn title(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(70)
        .collect()
}

/// Whole frames and timecode at the sequence's rate.
struct Clock {
    rate: RationalTime,
    /// How frames are numbered.
    timecode: prism_timeline::Timecode,
}

impl Clock {
    fn new(rate: RationalTime, drop_frame: bool) -> Result<Self, InterchangeError> {
        let timecode = prism_timeline::Timecode::new(rate, drop_frame)
            .ok_or_else(|| InterchangeError::Time("the frame rate".to_owned()))?;
        Ok(Self { rate, timecode })
    }

    /// `time` in whole frames, rounded to the nearest, and whether it
    /// needed rounding.
    fn frames(&self, time: RationalTime) -> Result<(i64, bool), InterchangeError> {
        // frames = time × rate = (v / t) × (r / s), rounded half up.
        let numerator = i128::from(time.value()) * i128::from(self.rate.value());
        let denominator = i128::from(time.timescale()) * i128::from(self.rate.timescale());
        let whole = (2 * numerator + denominator).div_euclid(2 * denominator);
        let exact = numerator.rem_euclid(denominator) == 0;
        let whole =
            i64::try_from(whole).map_err(|_| InterchangeError::Time(format!("{time:?}")))?;
        Ok((whole, !exact))
    }

    fn timecode(&self, frames: i64) -> String {
        self.timecode.format(frames.max(0))
    }
}

struct Writer {
    clock: Clock,
    text: String,
    event: u32,
    rounded: bool,
    clip_markers: usize,
}

/// A clip placed on the record side, in frames.
struct Placed<'a> {
    clip: &'a Clip,
    record_in: i64,
    record_out: i64,
}

impl Writer {
    fn frames(&mut self, time: RationalTime) -> Result<i64, InterchangeError> {
        let (frames, rounded) = self.clock.frames(time)?;
        self.rounded |= rounded;
        Ok(frames)
    }

    /// Writes the track's events, each followed by the sequence markers
    /// within it; returns how many markers fell outside every event.
    fn track(&mut self, track: &Track, markers: &[Marker]) -> Result<usize, InterchangeError> {
        let start = RationalTime::from_integer(RECORD_START_SECONDS);
        let mut at = RationalTime::ZERO;
        let mut placed: Vec<Placed<'_>> = Vec::new();
        for item in &track.items {
            if let Item::Clip(clip) = item {
                let record_in = self.frames(start.checked_add(at)?)?;
                let record_out = self.frames(start.checked_add(at)?.checked_add(clip.duration)?)?;
                placed.push(Placed {
                    clip,
                    record_in,
                    record_out,
                });
            }
            at = at.checked_add(item.duration())?;
        }
        let mut marker_frames = Vec::with_capacity(markers.len());
        for marker in markers {
            marker_frames.push((self.frames(start.checked_add(marker.time)?)?, marker));
        }
        let befores = self.befores(track)?;
        let mut written = 0;
        for index in 0..placed.len() {
            let (record_in, record_out) = self.event(&placed, index, &befores)?;
            for (frame, marker) in &marker_frames {
                if record_in <= *frame && *frame < record_out {
                    self.locator(*frame, marker);
                    written += 1;
                }
            }
        }
        Ok(markers.len() - written)
    }

    /// Writes clip `index`'s event and returns its record range.
    fn event(
        &mut self,
        placed: &[Placed<'_>],
        index: usize,
        befores: &std::collections::BTreeMap<usize, (i64, i64)>,
    ) -> Result<(i64, i64), InterchangeError> {
        let clip = &placed[index];
        let shift_in = befores.get(&index).map_or(0, |(before, _)| *before);
        let shift_out = befores.get(&(index + 1)).map_or(0, |(before, _)| *before);
        let record_in = clip.record_in - shift_in;
        let record_out = clip.record_out - shift_out;
        let source_in = self.source_frame(clip.clip, -shift_in)?;
        let source_out = self.source_frame(clip.clip, record_out - clip.record_in)?;
        self.event += 1;
        let number = self.event;
        if let (Some((_, length)), Some(previous)) = (
            befores.get(&index),
            index.checked_sub(1).map(|at| &placed[at]),
        ) {
            // The outgoing clip holds at its last frame for no time, then
            // dissolves into this one.
            let previous_out = self.source_frame(previous.clip, record_in - previous.record_in)?;
            self.line(
                number,
                "C   ",
                (previous_out, previous_out),
                (record_in, record_in),
            );
            let kind = format!("D    {length:03}");
            self.line(
                number,
                &kind,
                (source_in, source_out),
                (record_in, record_out),
            );
            self.names(Some(previous.clip), clip.clip);
        } else {
            self.line(
                number,
                "C   ",
                (source_in, source_out),
                (record_in, record_out),
            );
            self.names(None, clip.clip);
        }
        self.motion(clip.clip, source_in);
        self.clip_markers += clip.clip.markers.len();
        Ok((record_in, record_out))
    }

    /// Each transition's (frames before the cut, length) by the index of
    /// the clip after it.
    fn befores(
        &mut self,
        track: &Track,
    ) -> Result<std::collections::BTreeMap<usize, (i64, i64)>, InterchangeError> {
        let mut befores = std::collections::BTreeMap::new();
        let mut clips = 0;
        let mut pending = None;
        for item in &track.items {
            match item {
                Item::Transition(transition) => {
                    let before = self.frames(transition.before_cut)?;
                    let length =
                        self.frames(transition.before_cut.checked_add(transition.after_cut)?)?;
                    pending = Some((before, length));
                }
                Item::Gap(duration) if duration.is_positive() => pending = None,
                Item::Gap(_) => {}
                Item::Clip(_) => {
                    if let Some(transition) = pending.take()
                        && clips > 0
                    {
                        befores.insert(clips, transition);
                    }
                    clips += 1;
                }
            }
        }
        Ok(befores)
    }

    /// The source frame shown `offset` record frames after the clip's
    /// start (negative before it).
    fn source_frame(&mut self, clip: &Clip, offset: i64) -> Result<i64, InterchangeError> {
        let start = self.frames(clip.source_start)?;
        if clip.held {
            return Ok(start);
        }
        // offset × speed, in frames, rounded to the nearest.
        let numerator = i128::from(offset) * i128::from(clip.speed.value());
        let denominator = i128::from(clip.speed.timescale());
        let scaled = (2 * numerator + denominator).div_euclid(2 * denominator);
        let scaled =
            i64::try_from(scaled).map_err(|_| InterchangeError::Time("a speed".to_owned()))?;
        Ok(start + scaled)
    }

    fn line(&mut self, number: u32, kind: &str, source: (i64, i64), record: (i64, i64)) {
        let _ = writeln!(
            self.text,
            "{number:03}  AX       V     {kind} {} {} {} {}",
            self.clock.timecode(source.0),
            self.clock.timecode(source.1),
            self.clock.timecode(record.0),
            self.clock.timecode(record.1)
        );
    }

    fn names(&mut self, from: Option<&Clip>, to: &Clip) {
        if let Some(from) = from {
            let _ = writeln!(self.text, "* FROM CLIP NAME: {}", title(&from.name));
            let _ = writeln!(self.text, "* TO CLIP NAME: {}", title(&to.name));
        } else {
            let _ = writeln!(self.text, "* FROM CLIP NAME: {}", title(&to.name));
        }
        let _ = writeln!(self.text, "* SOURCE FILE: {}", title(&to.path));
    }

    /// An `M2` line for a clip that is not at normal speed.
    fn motion(&mut self, clip: &Clip, source_in: i64) {
        let normal = RationalTime::from_integer(1);
        if !clip.held && clip.speed == normal {
            return;
        }
        let fps = if clip.held {
            0.0
        } else {
            crate::time::rate_f64(clip.speed) * crate::time::rate_f64(self.clock.rate)
        };
        let _ = writeln!(
            self.text,
            "M2   AX       {fps:05.1}                {}",
            self.clock.timecode(source_in)
        );
    }

    fn locator(&mut self, frame: i64, marker: &Marker) {
        let color = match marker.color {
            MarkerColor::Red => "RED",
            MarkerColor::Rose => "PINK",
            MarkerColor::Violet => "PURPLE",
            MarkerColor::Blue => "BLUE",
            MarkerColor::Cyan => "CYAN",
            MarkerColor::Green => "GREEN",
            MarkerColor::Yellow => "YELLOW",
            MarkerColor::Amber => "ORANGE",
        };
        let _ = writeln!(
            self.text,
            "* LOC: {} {color:<7} {}",
            self.clock.timecode(frame),
            title(&marker.label)
        );
    }
}

#[cfg(test)]
#[path = "edl_tests.rs"]
mod tests;

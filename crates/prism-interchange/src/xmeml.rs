//! Final Cut Pro 7 XML (`xmeml` version 5, `.xml`), the timeline format
//! Premiere Pro and `DaVinci` Resolve import and export most reliably
//! (`docs/QUESTIONS.md`, "Premiere and Resolve XML").
//!
//! Every time is a whole frame at the sequence's timebase. Each track's
//! clips are `clipitem`s with their record `start`/`end` and source
//! `in`/`out`, a `transitionitem` spans a dissolve across the cut, a
//! speed change is a Time Remap filter (0% for a held frame), clips in a
//! link group name each other in `link` elements, and markers are in
//! frames: sequence markers at sequence time, clip markers at source time.

use crate::Report;
use crate::fcpxml::TRANSITION_NAMES;
use crate::model::{Clip, Item, Marker, Timeline, Track};
use crate::time::{rate_f64, to_frames};
use crate::url::file_url;
use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;
use quick_xml::escape::escape;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(crate) const FORMAT: &str = "Final Cut Pro 7 XML";

/// The written timebase and NTSC flag for `rate`, and the exact rate they
/// stand for. A rate xmeml cannot name is rounded to whole frames.
pub(crate) fn timebase(rate: RationalTime) -> (i64, bool, RationalTime) {
    if rate.timescale() == 1001 && rate.value() % 1000 == 0 {
        return (rate.value() / 1000, true, rate);
    }
    if rate.timescale() == 1 {
        return (rate.value(), false, rate);
    }
    #[allow(clippy::cast_possible_truncation)]
    let whole = (rate_f64(rate).round() as i64).max(1);
    (whole, false, RationalTime::from_integer(whole))
}

/// `timeline` as an xmeml version 5 document, and what it could not carry.
#[must_use]
pub fn write_xmeml(timeline: &Timeline) -> (String, Report) {
    let (base, ntsc, rate) = timebase(timeline.frame_rate);
    let drop_frame = timeline.drop_frame && rate == timeline.frame_rate;
    let mut writer = Writer::new(
        rate,
        format!(
            "<rate><timebase>{base}</timebase><ntsc>{}</ntsc></rate>",
            if ntsc { "TRUE" } else { "FALSE" }
        ),
    );
    if rate != timeline.frame_rate {
        writer.report.note(format!(
            "the frame rate of {:.3} fps was written as {base} fps: xmeml counts whole frames",
            rate_f64(timeline.frame_rate)
        ));
    }
    writer.plan(timeline);
    let counted = writer.off_frame;
    let duration = timeline
        .tracks
        .iter()
        .map(|track| {
            let end = track
                .items
                .iter()
                .try_fold(RationalTime::ZERO, |sum, item| {
                    sum.checked_add(item.duration())
                })
                .unwrap_or(RationalTime::ZERO);
            writer.frames(end)
        })
        .max()
        .unwrap_or(0);
    // Track ends are counted where their clips end.
    writer.off_frame = counted;
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\">\n",
    );
    let _ = writeln!(
        text,
        "  <sequence id=\"sequence-1\">\n    <name>{}</name>\n    <duration>{duration}</duration>\n    {}\n    <timecode>\n      {}\n      <string>{}</string>\n      <frame>0</frame>\n      <displayformat>{}</displayformat>\n    </timecode>\n    <media>\n      <video>",
        escape(timeline.name.as_str()),
        writer.rate_xml,
        writer.rate_xml,
        if drop_frame {
            "00:00:00;00"
        } else {
            "00:00:00:00"
        },
        if drop_frame { "DF" } else { "NDF" }
    );
    if let Some((width, height)) = timeline.canvas {
        let _ = writeln!(
            text,
            "        <format>\n          <samplecharacteristics>\n            {}\n            <width>{width}</width>\n            <height>{height}</height>\n          </samplecharacteristics>\n        </format>",
            writer.rate_xml
        );
    }
    let mut numbers = BTreeMap::new();
    for track in &timeline.tracks {
        let count = numbers.entry(track.kind == TrackKind::Audio).or_insert(0);
        *count += 1;
        let default = format!("{}{count}", kind_letter(track.kind));
        writer.renamed += usize::from(track.name != default);
    }
    for kind in [TrackKind::Video, TrackKind::Audio] {
        if kind == TrackKind::Audio {
            text.push_str("      </video>\n      <audio>\n");
        }
        for track in timeline.tracks.iter().filter(|track| track.kind == kind) {
            writer.track(&mut text, track);
        }
    }
    text.push_str("      </audio>\n    </media>\n");
    for marker in &timeline.markers {
        writer.marker(&mut text, marker, marker.time, 2);
    }
    text.push_str("  </sequence>\n</xmeml>\n");
    let report = writer.finish();
    (text, report)
}

const fn kind_letter(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Audio => "A",
        TrackKind::Video => "V",
    }
}

/// Where one clip sits, for the `link` elements of its group.
#[derive(Clone)]
struct Placed {
    id: String,
    audio: bool,
    track: usize,
    clip: usize,
}

struct Writer {
    rate: RationalTime,
    rate_xml: String,
    /// File IDs by media path, `file-1` upward; true once written in full.
    files: BTreeMap<String, (String, bool)>,
    /// The last source frame any clip uses, by media path.
    file_lengths: BTreeMap<String, i64>,
    /// Every clip's place, in writing order.
    placed: Vec<Placed>,
    /// Each link group's members.
    groups: BTreeMap<u32, Vec<Placed>>,
    next_clip: usize,
    off_frame: usize,
    colours: usize,
    renamed: usize,
    held: usize,
    report: Report,
}

impl Writer {
    fn new(rate: RationalTime, rate_xml: String) -> Self {
        Self {
            rate,
            rate_xml,
            files: BTreeMap::new(),
            file_lengths: BTreeMap::new(),
            placed: Vec::new(),
            groups: BTreeMap::new(),
            next_clip: 0,
            off_frame: 0,
            colours: 0,
            renamed: 0,
            held: 0,
            report: Report::default(),
        }
    }

    /// `time` in whole frames, counting times between frames.
    fn frames(&mut self, time: RationalTime) -> i64 {
        let frames = to_frames(time, self.rate);
        let whole = frames.round();
        self.off_frame += usize::from((frames - whole).abs() > 1e-6);
        #[allow(clippy::cast_possible_truncation)]
        let whole = whole as i64;
        whole
    }

    /// Numbers every clip and file, and gathers link groups, before writing.
    fn plan(&mut self, timeline: &Timeline) {
        let mut tracks = BTreeMap::new();
        for track in &timeline.tracks {
            let audio = track.kind == TrackKind::Audio;
            let number = tracks.entry(audio).or_insert(0_usize);
            *number += 1;
            let mut index = 0;
            for item in &track.items {
                let Item::Clip(clip) = item else { continue };
                index += 1;
                let next = self.files.len() + 1;
                self.files
                    .entry(clip.path.clone())
                    .or_insert_with(|| (format!("file-{next}"), false));
                let place = Placed {
                    id: format!("clipitem-{}", self.placed.len() + 1),
                    audio,
                    track: *number,
                    clip: index,
                };
                if let Some(link) = clip.link {
                    self.groups.entry(link).or_default().push(place.clone());
                }
                self.placed.push(place);
                let end = self.source_end(clip);
                let length = self.file_lengths.entry(clip.path.clone()).or_insert(0);
                *length = (*length).max(end);
            }
        }
        // Planning counted nothing written.
        self.off_frame = 0;
    }

    /// The source frame after the last one `clip` shows.
    fn source_end(&mut self, clip: &Clip) -> i64 {
        let first = self.frames(clip.source_start);
        if clip.held {
            return first + 1;
        }
        let span = clip
            .duration
            .checked_mul_ratio(clip.speed, RationalTime::from_integer(1))
            .unwrap_or(clip.duration);
        clip.source_start
            .checked_add(span)
            .map_or(first, |end| self.frames(end))
    }

    fn finish(mut self) -> Report {
        self.report.count(
            self.off_frame,
            "time between frames was",
            "times between frames were",
            "rounded to the nearest frame: xmeml counts whole frames",
        );
        self.report.count(
            self.colours,
            "marker colour was",
            "marker colours were",
            "left out: xmeml markers have no colour",
        );
        self.report.count(
            self.renamed,
            "track name was",
            "track names were",
            "left out: xmeml tracks are numbered, not named",
        );
        self.report.count(
            self.held,
            "held frame was",
            "held frames were",
            "written as 0% speed, which some editors do not read",
        );
        self.report
    }

    fn track(&mut self, text: &mut String, track: &Track) {
        let _ = writeln!(
            text,
            "        <track>\n          <enabled>{}</enabled>\n          <locked>{}</locked>",
            if track.enabled { "TRUE" } else { "FALSE" },
            if track.locked { "TRUE" } else { "FALSE" }
        );
        let mut at = RationalTime::ZERO;
        for item in &track.items {
            match item {
                Item::Gap(_) => {}
                Item::Transition(transition) => {
                    let start = at.checked_sub(transition.before_cut).unwrap_or(at);
                    let end = at.checked_add(transition.after_cut).unwrap_or(at);
                    let alignment = if transition.before_cut.is_zero() {
                        "start"
                    } else if transition.after_cut.is_zero() {
                        "end"
                    } else {
                        "center"
                    };
                    let (start, end) = (self.frames(start), self.frames(end));
                    let audio = track.kind == TrackKind::Audio;
                    let name = transition_name(transition.kind);
                    let _ = writeln!(
                        text,
                        "          <transitionitem>\n            {}\n            <start>{start}</start>\n            <end>{end}</end>\n            <alignment>{alignment}</alignment>\n            <effect>\n              <name>{name}</name>\n              <effectid>{name}</effectid>\n              <effectcategory>{}</effectcategory>\n              <effecttype>transition</effecttype>\n              <mediatype>{}</mediatype>\n            </effect>\n          </transitionitem>",
                        self.rate_xml,
                        if audio { "audio" } else { "Dissolve" },
                        if audio { "audio" } else { "video" },
                    );
                }
                Item::Clip(clip) => self.clip(text, clip, at, track),
            }
            at = at.checked_add(item.duration()).unwrap_or(at);
        }
        text.push_str("        </track>\n");
    }

    fn clip(&mut self, text: &mut String, clip: &Clip, at: RationalTime, track: &Track) {
        let place = self.placed[self.next_clip].clone();
        self.next_clip += 1;
        let audio = track.kind == TrackKind::Audio;
        let end = at.checked_add(clip.duration).unwrap_or(at);
        let (start, end) = (self.frames(at), self.frames(end));
        let source_in = self.frames(clip.source_start);
        let source_out = self.source_end(clip);
        let length = self.file_lengths.get(&clip.path).copied().unwrap_or(0);
        let _ = writeln!(
            text,
            "          <clipitem id=\"{}\">\n            <name>{}</name>\n            <enabled>{}</enabled>\n            <duration>{length}</duration>\n            {}\n            <start>{start}</start>\n            <end>{end}</end>\n            <in>{source_in}</in>\n            <out>{source_out}</out>",
            place.id,
            escape(clip.name.as_str()),
            if clip.enabled { "TRUE" } else { "FALSE" },
            self.rate_xml
        );
        self.file(text, &clip.path, length);
        if audio {
            text.push_str("            <sourcetrack>\n              <mediatype>audio</mediatype>\n              <trackindex>1</trackindex>\n            </sourcetrack>\n");
        }
        let normal = RationalTime::from_integer(1);
        if clip.held || clip.speed != normal {
            self.held += usize::from(clip.held);
            let percent = if clip.held {
                0.0
            } else {
                rate_f64(clip.speed) * 100.0
            };
            let _ = writeln!(
                text,
                "            <filter>\n              <effect>\n                <name>Time Remap</name>\n                <effectid>timeremap</effectid>\n                <effectcategory>motion</effectcategory>\n                <effecttype>motion</effecttype>\n                <mediatype>{}</mediatype>\n                <parameter>\n                  <parameterid>speed</parameterid>\n                  <name>speed</name>\n                  <value>{percent}</value>\n                </parameter>\n                <parameter>\n                  <parameterid>reverse</parameterid>\n                  <name>reverse</name>\n                  <value>FALSE</value>\n                </parameter>\n              </effect>\n            </filter>",
                if audio { "audio" } else { "video" }
            );
        }
        if let Some(members) = clip.link.and_then(|link| self.groups.get(&link)) {
            for member in members {
                let _ = writeln!(
                    text,
                    "            <link>\n              <linkclipref>{}</linkclipref>\n              <mediatype>{}</mediatype>\n              <trackindex>{}</trackindex>\n              <clipindex>{}</clipindex>\n            </link>",
                    member.id,
                    if member.audio { "audio" } else { "video" },
                    member.track,
                    member.clip
                );
            }
        }
        for marker in &clip.markers {
            self.marker(text, marker, marker.time, 6);
        }
        text.push_str("          </clipitem>\n");
    }

    /// The clip's `file`: in full the first time, by ID afterwards.
    fn file(&mut self, text: &mut String, path: &str, length: i64) {
        let Some((id, written)) = self.files.get_mut(path) else {
            return;
        };
        if *written {
            let _ = writeln!(text, "            <file id=\"{id}\"/>");
            return;
        }
        *written = true;
        let name = std::path::Path::new(path).file_name().map_or_else(
            || path.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let _ = writeln!(
            text,
            "            <file id=\"{id}\">\n              <name>{}</name>\n              <pathurl>{}</pathurl>\n              {}\n              <duration>{length}</duration>\n              <media>\n                <video/>\n                <audio/>\n              </media>\n            </file>",
            escape(name.as_str()),
            escape(file_url(path).as_str()),
            self.rate_xml
        );
    }

    fn marker(&mut self, text: &mut String, marker: &Marker, at: RationalTime, depth: usize) {
        self.colours += usize::from(marker.color != MarkerColor::default());
        let indent = "  ".repeat(depth);
        let start = self.frames(at);
        let end = if marker.duration.is_positive() {
            at.checked_add(marker.duration)
                .map_or(-1, |end| self.frames(end))
        } else {
            -1
        };
        let _ = writeln!(
            text,
            "{indent}<marker>\n{indent}  <name>{}</name>\n{indent}  <comment>{}</comment>\n{indent}  <in>{start}</in>\n{indent}  <out>{end}</out>\n{indent}</marker>",
            escape(marker.label.as_str()),
            escape(marker.comment.as_str())
        );
    }
}

fn transition_name(kind: TransitionKind) -> &'static str {
    TRANSITION_NAMES
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("Cross Dissolve", |(_, name)| name)
}

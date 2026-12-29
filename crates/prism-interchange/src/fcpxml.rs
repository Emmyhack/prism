//! Final Cut Pro XML 1.10 (`.fcpxml`).
//!
//! Prism's tracks are not Final Cut's magnetic storyline, so the writer
//! keeps every track's timing exact: the primary storyline is one gap as
//! long as the sequence, and each track is a storyline connected to it on a
//! lane of its own (video upward from 1, audio downward from -1), with its
//! clips, gaps and transitions in order. Sequence markers sit on that gap.
//! Clips carry `srcEnable` so a picture clip brings no sound of its own; a
//! link group is kept as `com.prism.link` metadata.

use crate::Report;
use crate::model::{Clip, Item, Marker, Timeline, Track};
use crate::url::file_url;
use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;
use quick_xml::escape::escape;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(crate) const FORMAT: &str = "FCPXML";

/// Metadata key for a clip's link group.
pub(crate) const LINK_KEY: &str = "com.prism.link";

/// Transition names written, and read back, for each kind.
pub(crate) const TRANSITION_NAMES: [(TransitionKind, &str); 13] = [
    (TransitionKind::Dissolve, "Cross Dissolve"),
    (TransitionKind::DipToBlack, "Dip to Black"),
    (TransitionKind::DipToWhite, "Dip to White"),
    (TransitionKind::Wipe, "Wipe"),
    (TransitionKind::Push, "Push"),
    (TransitionKind::Slide, "Slide"),
    (TransitionKind::DipToColour, "Dip to Color"),
    (TransitionKind::IrisRound, "Iris Round"),
    (TransitionKind::IrisBox, "Iris Box"),
    (TransitionKind::ClockWipe, "Clock Wipe"),
    (TransitionKind::ConstantPower, "Constant Power"),
    (TransitionKind::ConstantGain, "Constant Gain"),
    (TransitionKind::ExponentialFade, "Exponential Fade"),
];

/// A time as FCPXML writes it: `0s`, `3s` or `1001/30000s`.
pub(crate) fn fcp_time(time: RationalTime) -> String {
    match time.timescale() {
        _ if time.is_zero() => "0s".to_owned(),
        1 => format!("{}s", time.value()),
        timescale => format!("{}/{timescale}s", time.value()),
    }
}

/// `timeline` as an FCPXML 1.10 document, and what it could not carry.
#[must_use]
pub fn write_fcpxml(timeline: &Timeline) -> (String, Report) {
    let mut writer = Writer::default();
    for track in &timeline.tracks {
        for item in &track.items {
            if let Item::Clip(clip) = item {
                writer.asset(clip);
            }
        }
    }
    let total = timeline
        .tracks
        .iter()
        .map(|track| {
            track
                .items
                .iter()
                .try_fold(RationalTime::ZERO, |sum, item| {
                    sum.checked_add(item.duration())
                })
                .unwrap_or(RationalTime::ZERO)
        })
        .max()
        .filter(|total| total.is_positive())
        .unwrap_or_else(|| frame(timeline.frame_rate));
    let (width, height) = timeline.canvas.unwrap_or((1920, 1080));
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n<fcpxml version=\"1.10\">\n    <resources>\n",
    );
    let _ = writeln!(
        text,
        "        <format id=\"r1\" frameDuration=\"{}\" width=\"{width}\" height=\"{height}\"/>",
        fcp_time(frame(timeline.frame_rate))
    );
    for (path, id) in &writer.assets {
        let name = std::path::Path::new(path)
            .file_stem()
            .map_or_else(|| path.clone(), |stem| stem.to_string_lossy().into_owned());
        let _ = writeln!(
            text,
            "        <asset id=\"{id}\" name=\"{}\" start=\"0s\" hasVideo=\"1\" hasAudio=\"1\" format=\"r1\">\n            <media-rep kind=\"original-media\" src=\"{}\"/>\n        </asset>",
            escape(name.as_str()),
            escape(file_url(path).as_str())
        );
    }
    let _ = writeln!(
        text,
        "    </resources>\n    <library>\n        <event name=\"Prism\">\n            <project name=\"{}\">\n                <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"{}\" audioLayout=\"stereo\" audioRate=\"48k\">\n                    <spine>\n                        <gap name=\"Gap\" offset=\"0s\" start=\"0s\" duration=\"{}\">",
        escape(timeline.name.as_str()),
        fcp_time(total),
        if timeline.drop_frame { "DF" } else { "NDF" },
        fcp_time(total)
    );
    let (mut video, mut audio) = (0_i32, 0_i32);
    for track in &timeline.tracks {
        let lane = if track.kind == TrackKind::Audio {
            audio -= 1;
            audio
        } else {
            video += 1;
            video
        };
        writer.storyline(&mut text, track, lane);
    }
    for marker in &timeline.markers {
        writer.marker(&mut text, marker, marker.time, 7);
    }
    text.push_str("                        </gap>\n                    </spine>\n                </sequence>\n            </project>\n        </event>\n    </library>\n</fcpxml>\n");
    (text, writer.report())
}

/// One frame at `rate`.
fn frame(rate: RationalTime) -> RationalTime {
    u32::try_from(rate.value())
        .ok()
        .and_then(|value| RationalTime::new(i64::from(rate.timescale()), value).ok())
        .unwrap_or(RationalTime::from_integer(1))
}

#[derive(Default)]
struct Writer {
    /// Asset IDs by media path, `r2` upward.
    assets: BTreeMap<String, String>,
    locked: usize,
    colours: usize,
}

impl Writer {
    fn asset(&mut self, clip: &Clip) {
        let next = self.assets.len() + 2;
        self.assets
            .entry(clip.path.clone())
            .or_insert_with(|| format!("r{next}"));
    }

    fn report(&self) -> Report {
        let mut report = Report::default();
        report.count(
            self.locked,
            "track lock was",
            "track locks were",
            "left out: FCPXML has no locked tracks",
        );
        report.count(
            self.colours,
            "marker colour was",
            "marker colours were",
            "left out: FCPXML markers have no colour",
        );
        report
    }

    fn storyline(&mut self, text: &mut String, track: &Track, lane: i32) {
        self.locked += usize::from(track.locked);
        let _ = writeln!(
            text,
            "                            <spine lane=\"{lane}\" offset=\"0s\" name=\"{}\">",
            escape(track.name.as_str())
        );
        let mut at = RationalTime::ZERO;
        for item in &track.items {
            match item {
                Item::Gap(duration) => {
                    let _ = writeln!(
                        text,
                        "                                <gap name=\"Gap\" offset=\"{}\" start=\"0s\" duration=\"{}\"/>",
                        fcp_time(at),
                        fcp_time(*duration)
                    );
                }
                Item::Transition(transition) => {
                    let name = TRANSITION_NAMES
                        .iter()
                        .find(|(kind, _)| *kind == transition.kind)
                        .map_or("Cross Dissolve", |(_, name)| name);
                    let start = at.checked_sub(transition.before_cut).unwrap_or(at);
                    let length = transition
                        .before_cut
                        .checked_add(transition.after_cut)
                        .unwrap_or(transition.before_cut);
                    let _ = writeln!(
                        text,
                        "                                <transition name=\"{name}\" offset=\"{}\" duration=\"{}\"/>",
                        fcp_time(start),
                        fcp_time(length)
                    );
                }
                Item::Clip(clip) => self.clip(text, clip, at, track),
            }
            at = at.checked_add(item.duration()).unwrap_or(at);
        }
        text.push_str("                            </spine>\n");
    }

    fn clip(&mut self, text: &mut String, clip: &Clip, at: RationalTime, track: &Track) {
        let audio = track.kind == TrackKind::Audio;
        let _ = writeln!(
            text,
            "                                <asset-clip ref=\"{}\" name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\" srcEnable=\"{}\"{}{}>",
            self.assets.get(&clip.path).map_or("r2", String::as_str),
            escape(clip.name.as_str()),
            fcp_time(at),
            fcp_time(clip.source_start),
            fcp_time(clip.duration),
            if audio { "audio" } else { "video" },
            if audio { " audioRole=\"dialogue\"" } else { "" },
            // A hidden track is written as every clip off (#684).
            if track.enabled && clip.enabled {
                ""
            } else {
                " enabled=\"0\""
            },
        );
        let normal = RationalTime::from_integer(1);
        if clip.held || clip.speed != normal {
            // The clip's own time runs from its start for its duration; the
            // values are the source times shown.
            let end = clip
                .source_start
                .checked_add(clip.duration)
                .unwrap_or(clip.source_start);
            let shown = if clip.held {
                clip.source_start
            } else {
                clip.duration
                    .checked_mul_ratio(clip.speed, normal)
                    .and_then(|span| clip.source_start.checked_add(span))
                    .unwrap_or(end)
            };
            let _ = write!(
                text,
                "                                    <timeMap>\n                                        <timept time=\"{}\" value=\"{}\" interp=\"linear\"/>\n                                        <timept time=\"{}\" value=\"{}\" interp=\"linear\"/>\n                                    </timeMap>\n",
                fcp_time(clip.source_start),
                fcp_time(clip.source_start),
                fcp_time(end),
                fcp_time(shown)
            );
        }
        for marker in &clip.markers {
            // Markers are at source times; the clip's own time runs at its
            // speed from its start.
            let local = marker
                .time
                .checked_sub(clip.source_start)
                .and_then(|offset| offset.checked_mul_ratio(normal, clip.speed))
                .and_then(|offset| clip.source_start.checked_add(offset))
                .unwrap_or(marker.time);
            self.marker(text, marker, local, 9);
        }
        if let Some(link) = clip.link {
            let _ = write!(
                text,
                "                                    <metadata>\n                                        <md key=\"{LINK_KEY}\" value=\"{link}\"/>\n                                    </metadata>\n"
            );
        }
        text.push_str("                                </asset-clip>\n");
    }

    fn marker(&mut self, text: &mut String, marker: &Marker, at: RationalTime, depth: usize) {
        self.colours += usize::from(marker.color != MarkerColor::default());
        let indent = "    ".repeat(depth);
        let duration = if marker.duration.is_positive() {
            format!(" duration=\"{}\"", fcp_time(marker.duration))
        } else {
            String::new()
        };
        let note = if marker.comment.is_empty() {
            String::new()
        } else {
            format!(" note=\"{}\"", escape(marker.comment.as_str()))
        };
        let _ = writeln!(
            text,
            "{indent}<marker start=\"{}\"{duration} value=\"{}\"{note}/>",
            fcp_time(at),
            escape(marker.label.as_str())
        );
    }
}

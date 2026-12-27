//! Reading FCPXML (1.8 to 1.11) into a [`Timeline`].
//!
//! Final Cut's magnetic timeline becomes tracks: the primary storyline is
//! V1, each lane of connected clips or storylines a track of its own (video
//! lanes above, audio lanes below), and a lane whose clips overlap spills
//! onto another track. A picture clip that also carries its sound brings
//! that sound onto an audio track beneath, linked to it.

use crate::fcpxml::{FORMAT, LINK_KEY};
use crate::model::{Item, Marker, Timeline};
use crate::url::path_of_url;
use crate::{InterchangeError, Report};
use prism_timeline::RationalTime;
use quick_xml::events::{BytesStart, Event};
use std::collections::BTreeMap;

/// One element: its name, attributes and children (text is not needed).
#[derive(Debug, Default)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Self>,
}

impl Node {
    fn get(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The first element named `name` here or anywhere below.
    fn find(&self, name: &str) -> Option<&Self> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(name))
    }
}

fn malformed(reason: impl Into<String>) -> InterchangeError {
    InterchangeError::Malformed {
        format: FORMAT,
        reason: reason.into(),
    }
}

fn element(start: &BytesStart<'_>) -> Result<Node, InterchangeError> {
    let mut node = Node {
        name: String::from_utf8_lossy(start.name().as_ref()).into_owned(),
        ..Node::default()
    };
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| malformed(error.to_string()))?;
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|error| malformed(error.to_string()))?;
        node.attributes.push((
            String::from_utf8_lossy(attribute.key.as_ref()).into_owned(),
            value.into_owned(),
        ));
    }
    Ok(node)
}

/// The document's root element.
fn parse(text: &str) -> Result<Node, InterchangeError> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut open: Vec<Node> = Vec::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| malformed(error.to_string()))?
        {
            Event::Start(start) => open.push(element(&start)?),
            Event::Empty(start) => {
                let node = element(&start)?;
                match open.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => return Ok(node),
                }
            }
            Event::End(_) => {
                let node = open
                    .pop()
                    .ok_or_else(|| malformed("an unmatched end tag"))?;
                match open.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => return Ok(node),
                }
            }
            Event::Eof => return Err(malformed("the document ends early")),
            _ => {}
        }
    }
}

/// A time as FCPXML writes it: `0s`, `3s`, `1001/30000s` or `1.5s`.
fn time(text: &str) -> Result<RationalTime, InterchangeError> {
    let bad = || malformed(format!("a time of \"{text}\""));
    let number = text.trim().strip_suffix('s').ok_or_else(bad)?;
    if let Some((value, timescale)) = number.split_once('/') {
        let value: i64 = value.parse().map_err(|_| bad())?;
        let timescale: u32 = timescale.parse().map_err(|_| bad())?;
        return RationalTime::new(value, timescale).map_err(|_| bad());
    }
    if let Some((whole, fraction)) = number.split_once('.') {
        let digits = fraction.len().min(9);
        let scale = 10_u32.pow(u32::try_from(digits).map_err(|_| bad())?);
        let negative = whole.starts_with('-');
        let whole: i64 = whole.parse().map_err(|_| bad())?;
        let part: i64 = fraction[..digits].parse().map_err(|_| bad())?;
        let value = whole
            .checked_mul(i64::from(scale))
            .and_then(|value| {
                if negative {
                    value.checked_sub(part)
                } else {
                    value.checked_add(part)
                }
            })
            .ok_or_else(bad)?;
        return RationalTime::new(value, scale).map_err(|_| bad());
    }
    Ok(RationalTime::from_integer(
        number.parse().map_err(|_| bad())?,
    ))
}

fn time_or_zero(node: &Node, key: &str) -> Result<RationalTime, InterchangeError> {
    node.get(key).map_or(Ok(RationalTime::ZERO), time)
}

/// A media file in the resources.
struct Asset {
    path: String,
    has_audio: bool,
}

/// Where a track's items come from: the lane, and for sound carried by a
/// picture clip, the lane of that picture.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Lane {
    Video(i32),
    PictureSound(i32),
    /// An audio lane, by depth: lane -1 is 1.
    Audio(u32),
}

/// Items placed from `start` on one lane.
struct Segment {
    start: RationalTime,
    items: Vec<Item>,
    name: Option<String>,
    /// Clips placed, and how many of them are disabled.
    clips: usize,
    disabled: usize,
}

#[derive(Default)]
struct Reader {
    assets: BTreeMap<String, Asset>,
    segments: BTreeMap<Lane, Vec<Segment>>,
    markers: Vec<Marker>,
    next_link: u32,
    unsupported: usize,
    missing: usize,
    disabled: usize,
    reversed: usize,
    clamped: usize,
    varying: usize,
    held_audio: usize,
    lane_markers: usize,
}

/// Reads an FCPXML document: its first project's timeline, and what it
/// holds that Prism cannot carry.
///
/// # Errors
///
/// Returns [`InterchangeError::Malformed`] for a document that is not
/// FCPXML or has no project.
pub fn read_fcpxml(text: &str) -> Result<(Timeline, Report), InterchangeError> {
    let root = parse(text)?;
    if root.name != "fcpxml" {
        return Err(malformed("the document is not FCPXML"));
    }
    let mut reader = Reader {
        next_link: 1,
        ..Reader::default()
    };
    let mut formats = BTreeMap::new();
    if let Some(resources) = root.child("resources") {
        for resource in &resources.children {
            let Some(id) = resource.get("id") else {
                continue;
            };
            match resource.name.as_str() {
                "format" => {
                    formats.insert(id.to_owned(), resource);
                }
                "asset" => {
                    let source = resource
                        .children
                        .iter()
                        .find(|rep| {
                            rep.name == "media-rep" && rep.get("kind") != Some("proxy-media")
                        })
                        .and_then(|rep| rep.get("src"))
                        .or_else(|| resource.get("src"));
                    if let Some(source) = source {
                        reader.assets.insert(
                            id.to_owned(),
                            Asset {
                                path: path_of_url(source),
                                has_audio: resource.get("hasAudio") == Some("1"),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        reader.next_link = 1 + max_link(&root);
    }
    let project = root
        .find("project")
        .ok_or_else(|| malformed("the document has no project"))?;
    let sequence = project
        .child("sequence")
        .ok_or_else(|| malformed("the project has no sequence"))?;
    let format = sequence.get("format").and_then(|id| formats.get(id));
    let frame_duration = format
        .and_then(|format| format.get("frameDuration"))
        .map(time)
        .transpose()?
        .filter(|duration| duration.is_positive());
    let frame_rate = match frame_duration {
        Some(duration) => RationalTime::new(
            i64::from(duration.timescale()),
            u32::try_from(duration.value()).map_err(|_| malformed("a frame duration"))?,
        )?,
        None => RationalTime::from_integer(30),
    };
    let canvas = format.and_then(|format| {
        let side = |key| {
            format
                .get(key)?
                .parse::<u32>()
                .ok()
                .filter(|side| *side > 0)
        };
        Some((side("width")?, side("height")?))
    });
    let spine = sequence
        .child("spine")
        .ok_or_else(|| malformed("the sequence has no spine"))?;
    // The primary storyline counts from the sequence's start timecode.
    reader.storyline(spine, RationalTime::ZERO, 0, true)?;
    let tracks = reader.tracks()?;
    let mut report = reader.report();
    if frame_duration.is_none() {
        report.note("The file gives no frame rate; the sequence is 30 fps");
    }
    Ok((
        Timeline {
            name: project
                .get("name")
                .filter(|name| !name.trim().is_empty())
                .unwrap_or("Imported timeline")
                .to_owned(),
            frame_rate,
            drop_frame: sequence.get("tcFormat") == Some("DF")
                && prism_timeline::Timecode::allows_drop_frame(frame_rate),
            canvas,
            markers: std::mem::take(&mut reader.markers),
            tracks,
        },
        report,
    ))
}

/// The largest Prism link number in the document.
fn max_link(node: &Node) -> u32 {
    let own = if node.name == "md" && node.get("key") == Some(LINK_KEY) {
        node.get("value")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    } else {
        0
    };
    node.children.iter().map(max_link).fold(own, u32::max)
}

impl Reader {
    fn report(&self) -> Report {
        let mut report = Report::default();
        report.count(
            self.unsupported,
            "compound, multicam, synchronised or generated clip was",
            "compound, multicam, synchronised or generated clips were",
            "left as a gap",
        );
        report.count(
            self.missing,
            "clip with no media file was",
            "clips with no media file were",
            "left as a gap",
        );
        report.count(
            self.disabled,
            "disabled clip was",
            "disabled clips were",
            "imported as enabled",
        );
        report.count(
            self.reversed,
            "reversed clip plays",
            "reversed clips play",
            "forward: reverse it in Prism with Clip › Reverse",
        );
        report.count(
            self.clamped,
            "clip's speed was",
            "clips' speeds were",
            "limited to Prism's range of 0.1× to 10×",
        );
        report.count(
            self.varying,
            "clip's changing speed plays",
            "clips' changing speeds play",
            "at its average",
        );
        report.count(
            self.held_audio,
            "frozen audio clip plays",
            "frozen audio clips play",
            "normally",
        );
        report.count(
            self.lane_markers,
            "marker on a gap off the primary storyline was",
            "markers on gaps off the primary storyline were",
            "left out",
        );
        report
    }

    fn place(&mut self, lane: Lane, segment: Segment) {
        self.segments.entry(lane).or_default().push(segment);
    }
}

#[path = "fcpxml_storyline.rs"]
mod storyline;

#[cfg(test)]
#[path = "fcpxml_tests.rs"]
mod tests;

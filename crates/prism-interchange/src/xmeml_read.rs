//! Reading Final Cut Pro 7 XML (`xmeml`, as Premiere Pro, Resolve and
//! Final Cut Pro 7 write it) into a [`Timeline`].
//!
//! The first sequence is read. A clip whose `start` or `end` is -1 meets a
//! transition there, and the cut is placed by the transition's alignment.
//! Generators (colour mattes, titles), nested sequences, reversed speed and
//! disabled clips have no place in the neutral timeline and are reported.

use crate::model::{Clip, Item, Marker, Timeline, Track, Transition};
use crate::time::{exact_speed, from_frames};
use crate::url::path_of_url;
use crate::xmeml::FORMAT;
use crate::{InterchangeError, Report};
use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;
use quick_xml::events::{BytesStart, Event};
use std::collections::BTreeMap;

/// One element: its name, attributes, text and children.
#[derive(Debug, Default)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    text: String,
    children: Vec<Self>,
}

impl Node {
    fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.name == name)
    }

    fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The trimmed text of the child `name`.
    fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name).map(|child| child.text.trim())
    }

    fn number(&self, name: &str) -> Result<Option<i64>, InterchangeError> {
        self.text_of(name)
            .map(|text| {
                text.parse()
                    .map_err(|_| malformed(format!("<{name}> of \"{text}\"")))
            })
            .transpose()
    }

    fn flag(&self, name: &str, default: bool) -> bool {
        self.text_of(name)
            .map_or(default, |text| text.eq_ignore_ascii_case("true"))
    }

    /// The first element named `name` here or anywhere below.
    fn find(&self, name: &str) -> Option<&Self> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(name))
    }

    /// Every element named `name` here or below, in document order.
    fn all<'a>(&'a self, name: &str, found: &mut Vec<&'a Self>) {
        if self.name == name {
            found.push(self);
        }
        for child in &self.children {
            child.all(name, found);
        }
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
            Event::Text(text) => {
                if let Some(node) = open.last_mut() {
                    let text = text
                        .xml10_content()
                        .map_err(|error| malformed(error.to_string()))?;
                    node.text.push_str(&text);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(node) = open.last_mut() {
                    let name = String::from_utf8_lossy(reference.as_ref()).into_owned();
                    let resolved = match name.as_str() {
                        "amp" => "&".to_owned(),
                        "lt" => "<".to_owned(),
                        "gt" => ">".to_owned(),
                        "quot" => "\"".to_owned(),
                        "apos" => "'".to_owned(),
                        _ => reference
                            .resolve_char_ref()
                            .ok()
                            .flatten()
                            .map(String::from)
                            .ok_or_else(|| malformed(format!("the entity &{name};")))?,
                    };
                    node.text.push_str(&resolved);
                }
            }
            Event::CData(data) => {
                if let Some(node) = open.last_mut() {
                    node.text.push_str(&String::from_utf8_lossy(&data));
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

/// The exact rate of a `<rate>` element.
fn rate_of(rate: &Node) -> Result<RationalTime, InterchangeError> {
    let base = rate
        .number("timebase")?
        .filter(|base| (1..=1000).contains(base))
        .ok_or_else(|| malformed("a rate with no usable <timebase>"))?;
    Ok(if rate.flag("ntsc", false) {
        RationalTime::new(base * 1000, 1001)?
    } else {
        RationalTime::new(base, 1)?
    })
}

/// Transition names read, Premiere's and Final Cut Pro 7's.
const TRANSITIONS: [(&str, TransitionKind); 18] = [
    ("Cross Dissolve", TransitionKind::Dissolve),
    ("Additive Dissolve", TransitionKind::Dissolve),
    ("Film Dissolve", TransitionKind::Dissolve),
    ("Dip to Black", TransitionKind::DipToBlack),
    ("Dip to White", TransitionKind::DipToWhite),
    ("Wipe", TransitionKind::Wipe),
    ("Push", TransitionKind::Push),
    ("Slide", TransitionKind::Slide),
    ("Dip to Color", TransitionKind::DipToColour),
    ("Fade to Color", TransitionKind::DipToColour),
    ("Iris Round", TransitionKind::IrisRound),
    ("Iris Box", TransitionKind::IrisBox),
    ("Clock Wipe", TransitionKind::ClockWipe),
    ("Constant Power", TransitionKind::ConstantPower),
    ("Cross Fade (+3dB)", TransitionKind::ConstantPower),
    ("Constant Gain", TransitionKind::ConstantGain),
    ("Cross Fade (0dB)", TransitionKind::ConstantGain),
    ("Exponential Fade", TransitionKind::ExponentialFade),
];

/// What a read turned up that could not be carried, counted.
#[derive(Default)]
struct Notes {
    generators: usize,
    nested: usize,
    reversed: usize,
    disabled: usize,
    overlapping: usize,
    unknown_transitions: usize,
    edge_transitions: usize,
}

impl Notes {
    fn report(&self) -> Report {
        let mut report = Report::default();
        report.count(
            self.generators,
            "generator (colour matte, title or the like) was",
            "generators (colour mattes, titles or the like) were",
            "left out as a gap",
        );
        report.count(
            self.nested,
            "nested sequence was",
            "nested sequences were",
            "left out as a gap",
        );
        report.count(
            self.reversed,
            "reversed clip plays",
            "reversed clips play",
            "forwards: Prism does not import reverse speed",
        );
        report.count(
            self.disabled,
            "disabled clip was",
            "disabled clips were",
            "imported enabled",
        );
        report.count(
            self.overlapping,
            "overlapping clip was",
            "overlapping clips were",
            "left out",
        );
        report.count(
            self.unknown_transitions,
            "transition Prism does not have became",
            "transitions Prism does not have became",
            "a dissolve or crossfade",
        );
        report.count(
            self.edge_transitions,
            "transition from or to nothing was",
            "transitions from or to nothing were",
            "left out",
        );
        report
    }
}

/// A clip item with its record frames resolved.
struct Placed {
    start: i64,
    end: i64,
    clip: Clip,
}

/// A transition item's frames and kind.
struct Span {
    start: i64,
    end: i64,
    alignment: String,
    kind: TransitionKind,
}

struct Reader<'a> {
    rate: RationalTime,
    /// Media paths by file ID.
    files: BTreeMap<&'a str, String>,
    /// Link group numbers by clip item ID.
    links: BTreeMap<String, u32>,
    notes: Notes,
}

/// Reads the first sequence of an xmeml document, and what it held that
/// was left out or changed.
///
/// # Errors
///
/// Returns [`InterchangeError::Malformed`] when the document is not xmeml,
/// has no sequence or holds a value that cannot be read.
pub fn read_xmeml(text: &str) -> Result<(Timeline, Report), InterchangeError> {
    let root = parse(text)?;
    if root.name != "xmeml" {
        return Err(malformed(format!("the root element is <{}>", root.name)));
    }
    let sequence = root
        .find("sequence")
        .ok_or_else(|| malformed("there is no <sequence>"))?;
    let rate = rate_of(
        sequence
            .child("rate")
            .ok_or_else(|| malformed("the sequence has no <rate>"))?,
    )?;
    let mut reader = Reader {
        rate,
        files: BTreeMap::new(),
        links: link_groups(sequence),
        notes: Notes::default(),
    };
    let mut files = Vec::new();
    root.all("file", &mut files);
    for file in files {
        if let (Some(id), Some(url)) = (file.attribute("id"), file.text_of("pathurl")) {
            reader.files.insert(id, path_of_url(url));
        }
    }
    let media = sequence.child("media");
    let canvas = media
        .and_then(|media| media.child("video"))
        .and_then(|video| video.child("format"))
        .and_then(|format| format.child("samplecharacteristics"))
        .and_then(|sample| {
            let width = sample.number("width").ok()??;
            let height = sample.number("height").ok()??;
            Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
        })
        .filter(|(width, height)| *width > 0 && *height > 0);
    let mut tracks = Vec::new();
    for (kind, element) in [(TrackKind::Video, "video"), (TrackKind::Audio, "audio")] {
        let Some(group) = media.and_then(|media| media.child(element)) else {
            continue;
        };
        for (index, track) in group.children("track").enumerate() {
            tracks.push(reader.track(track, kind, index + 1)?);
        }
    }
    let markers = sequence
        .children("marker")
        .map(|marker| reader.marker(marker))
        .collect::<Result<Vec<_>, _>>()?;
    let timeline = Timeline {
        name: sequence.text_of("name").unwrap_or("Sequence").to_owned(),
        frame_rate: rate,
        drop_frame: sequence
            .child("timecode")
            .and_then(|timecode| timecode.text_of("displayformat"))
            .is_some_and(|format| format.trim().eq_ignore_ascii_case("DF"))
            && prism_timeline::Timecode::allows_drop_frame(rate),
        canvas,
        markers,
        tracks,
    };
    Ok((timeline, reader.notes.report()))
}

/// Link group numbers, from 1, for clip items that name others in `link`.
fn link_groups(sequence: &Node) -> BTreeMap<String, u32> {
    let mut items = Vec::new();
    sequence.all("clipitem", &mut items);
    // Each clip joins the group of the first clip it names.
    let mut group_of: BTreeMap<String, String> = BTreeMap::new();
    for item in &items {
        let Some(id) = item.attribute("id") else {
            continue;
        };
        let mut members: Vec<String> = item
            .children("link")
            .filter_map(|link| link.text_of("linkclipref"))
            .map(str::to_owned)
            .collect();
        if members.iter().all(|member| member == id) {
            continue;
        }
        members.push(id.to_owned());
        let root = members
            .iter()
            .find_map(|member| group_of.get(member).cloned())
            .unwrap_or_else(|| id.to_owned());
        for member in members {
            group_of.entry(member).or_insert_with(|| root.clone());
        }
    }
    let mut numbers: BTreeMap<String, u32> = BTreeMap::new();
    let mut links = BTreeMap::new();
    for item in &items {
        let Some(id) = item.attribute("id") else {
            continue;
        };
        if let Some(root) = group_of.get(id) {
            let next = u32::try_from(numbers.len() + 1).unwrap_or(u32::MAX);
            let number = *numbers.entry(root.clone()).or_insert(next);
            links.insert(id.to_owned(), number);
        }
    }
    links
}

impl Reader<'_> {
    fn time(&self, frames: i64) -> Result<RationalTime, InterchangeError> {
        #[allow(clippy::cast_precision_loss)]
        from_frames(frames as f64, self.rate, FORMAT)
    }

    fn marker(&self, marker: &Node) -> Result<Marker, InterchangeError> {
        let start = marker.number("in")?.unwrap_or(0).max(0);
        let end = marker.number("out")?.unwrap_or(-1);
        Ok(Marker {
            time: self.time(start)?,
            duration: if end > start {
                self.time(end - start)?
            } else {
                RationalTime::ZERO
            },
            label: marker.text_of("name").unwrap_or_default().to_owned(),
            comment: marker.text_of("comment").unwrap_or_default().to_owned(),
            color: MarkerColor::default(),
        })
    }

    fn track(
        &mut self,
        track: &Node,
        kind: TrackKind,
        number: usize,
    ) -> Result<Track, InterchangeError> {
        let mut spans = Vec::new();
        for item in track.children("transitionitem") {
            let (Some(start), Some(end)) = (item.number("start")?, item.number("end")?) else {
                continue;
            };
            let name = item
                .child("effect")
                .and_then(|effect| effect.text_of("name"))
                .unwrap_or_default();
            let kind = TRANSITIONS
                .iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(name))
                .map_or_else(
                    || {
                        self.notes.unknown_transitions += 1;
                        if kind == TrackKind::Audio {
                            TransitionKind::ConstantPower
                        } else {
                            TransitionKind::Dissolve
                        }
                    },
                    |(_, kind)| *kind,
                );
            spans.push(Span {
                start,
                end,
                alignment: item.text_of("alignment").unwrap_or("center").to_owned(),
                kind,
            });
        }
        let mut placed = Vec::new();
        for item in &track.children {
            match item.name.as_str() {
                "clipitem" => {
                    if let Some(clip) = self.clip(item, &spans)? {
                        placed.push(clip);
                    }
                }
                "generatoritem" => self.notes.generators += 1,
                _ => {}
            }
        }
        placed.sort_by_key(|clip| clip.start);
        let items = self.items(placed, &spans)?;
        Ok(Track {
            kind,
            name: format!(
                "{}{number}",
                if kind == TrackKind::Audio { "A" } else { "V" }
            ),
            enabled: track.flag("enabled", true),
            locked: track.flag("locked", false),
            items,
        })
    }

    /// Where a -1 `start` or `end` at a transition puts the cut: the
    /// latest (or earliest) transition that is `near`.
    fn cut_in(spans: &[Span], near: impl Fn(&Span) -> bool, latest: bool) -> Option<i64> {
        let candidates = spans.iter().filter(|span| near(span));
        let span = if latest {
            candidates.max_by_key(|span| span.start)
        } else {
            candidates.min_by_key(|span| span.start)
        };
        span.map(|span| match span.alignment.as_str() {
            "start" | "start-black" => span.start,
            "end" | "end-black" => span.end,
            _ => span.start + (span.end - span.start) / 2,
        })
    }

    fn clip(&mut self, item: &Node, spans: &[Span]) -> Result<Option<Placed>, InterchangeError> {
        let id = item.attribute("id").unwrap_or_default().to_owned();
        if item.child("sequence").is_some() {
            self.notes.nested += 1;
            return Ok(None);
        }
        let source_in = item.number("in")?.unwrap_or(0).max(0);
        let (mut start, mut end) = (
            item.number("start")?.unwrap_or(-1),
            item.number("end")?.unwrap_or(-1),
        );
        if start < 0 {
            // The last transition before the clip's end brings it in.
            start = Self::cut_in(spans, |span| end < 0 || span.start < end, true).unwrap_or(0);
        }
        if end < 0 {
            // The first transition after its start takes it out.
            end = Self::cut_in(spans, |span| span.end > start, false).unwrap_or(start);
        }
        if end <= start {
            return Ok(None);
        }
        let Some(path) = item
            .child("file")
            .and_then(|file| file.attribute("id"))
            .and_then(|id| self.files.get(id))
            .cloned()
        else {
            return Ok(None);
        };
        let (speed, held) = self.speed(item)?;
        if !item.flag("enabled", true) {
            self.notes.disabled += 1;
        }
        let markers = item
            .children("marker")
            .map(|marker| self.marker(marker))
            .collect::<Result<Vec<_>, _>>()?;
        let name = item
            .text_of("name")
            .filter(|name| !name.is_empty())
            .map_or_else(
                || {
                    std::path::Path::new(&path)
                        .file_name()
                        .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
                },
                str::to_owned,
            );
        Ok(Some(Placed {
            start,
            end,
            clip: Clip {
                name,
                path,
                source_start: self.time(source_in)?,
                duration: self.time(end - start)?,
                speed,
                held,
                markers,
                link: self.links.get(&id).copied(),
            },
        }))
    }

    /// The clip's speed and whether it holds one frame, from Time Remap.
    fn speed(&mut self, item: &Node) -> Result<(RationalTime, bool), InterchangeError> {
        let normal = RationalTime::from_integer(1);
        let Some(effect) = item
            .children("filter")
            .filter_map(|filter| filter.child("effect"))
            .find(|effect| {
                effect
                    .text_of("effectid")
                    .is_some_and(|id| id.eq_ignore_ascii_case("timeremap"))
            })
        else {
            return Ok((normal, false));
        };
        let parameter = |id: &str| {
            effect
                .children("parameter")
                .find(|parameter| parameter.text_of("parameterid") == Some(id))
                .and_then(|parameter| parameter.text_of("value"))
        };
        if parameter("reverse").is_some_and(|value| value.eq_ignore_ascii_case("true")) {
            self.notes.reversed += 1;
        }
        let Some(percent) = parameter("speed") else {
            return Ok((normal, false));
        };
        let percent: f64 = percent
            .parse()
            .map_err(|_| malformed(format!("a speed of \"{percent}\"")))?;
        if percent.abs() < 1e-9 {
            return Ok((normal, true));
        }
        Ok((exact_speed(percent.abs() / 100.0, FORMAT)?, false))
    }

    /// The track's items: gaps between clips, and transitions at the cuts
    /// they cross.
    fn items(
        &mut self,
        placed: Vec<Placed>,
        spans: &[Span],
    ) -> Result<Vec<Item>, InterchangeError> {
        let mut items = Vec::new();
        let mut cursor = 0;
        let mut used = vec![false; spans.len()];
        let mut previous_end = None;
        for clip in placed {
            if clip.start < cursor {
                self.notes.overlapping += 1;
                continue;
            }
            if clip.start > cursor {
                items.push(Item::Gap(self.time(clip.start - cursor)?));
            } else if previous_end == Some(clip.start)
                && let Some(index) = spans.iter().enumerate().position(|(index, span)| {
                    !used[index] && span.start <= clip.start && clip.start <= span.end
                })
            {
                used[index] = true;
                let span = &spans[index];
                items.push(Item::Transition(Transition {
                    before_cut: self.time(clip.start - span.start)?,
                    after_cut: self.time(span.end - clip.start)?,
                    kind: span.kind,
                }));
            }
            cursor = clip.end;
            previous_end = Some(clip.end);
            items.push(Item::Clip(clip.clip));
        }
        self.notes.edge_transitions += used.iter().filter(|used| !**used).count();
        Ok(items)
    }
}

#[cfg(test)]
#[path = "xmeml_tests.rs"]
mod tests;

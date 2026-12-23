//! `OpenTimelineIO`'s JSON form (`.otio`), written and read directly so no
//! Python is needed. Prism's own details that OTIO has no field for (a
//! locked track, linked clips, the kind of a dip) go under `metadata.prism`
//! so a Prism-to-Prism round trip keeps them; other editors ignore them.

use crate::model::{Clip, Item, Marker, Timeline, Track, Transition};
use crate::time::{exact_rate, exact_speed, from_frames, rate_f64, speed_f64, to_frames};
use crate::{InterchangeError, Report};
use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;

const FORMAT: &str = "OpenTimelineIO";

/// `timeline` as an `.otio` document.
#[must_use]
pub fn write_otio(timeline: &Timeline) -> String {
    let rate = timeline.frame_rate;
    let tracks: Vec<Value> = timeline
        .tracks
        .iter()
        .map(|track| write_track(track, rate))
        .collect();
    let document = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "metadata": {},
        "name": timeline.name,
        "global_start_time": null,
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "metadata": {},
            "name": "tracks",
            "source_range": null,
            "effects": [],
            "markers": timeline.markers.iter().map(|marker| write_marker(marker, rate)).collect::<Vec<_>>(),
            "enabled": true,
            "children": tracks,
        },
    });
    let mut text = serde_json::to_string_pretty(&document).unwrap_or_default();
    text.push('\n');
    text
}

fn write_time(time: RationalTime, rate: RationalTime) -> Value {
    json!({
        "OTIO_SCHEMA": "RationalTime.1",
        "rate": rate_f64(rate),
        "value": to_frames(time, rate),
    })
}

fn write_range(start: RationalTime, duration: RationalTime, rate: RationalTime) -> Value {
    json!({
        "OTIO_SCHEMA": "TimeRange.1",
        "start_time": write_time(start, rate),
        "duration": write_time(duration, rate),
    })
}

fn write_track(track: &Track, rate: RationalTime) -> Value {
    let mut prism = Map::new();
    if track.locked {
        prism.insert("locked".to_owned(), Value::Bool(true));
    }
    json!({
        "OTIO_SCHEMA": "Track.1",
        "metadata": metadata(prism),
        "name": track.name,
        "source_range": null,
        "effects": [],
        "markers": [],
        "enabled": track.enabled,
        "kind": if track.kind == TrackKind::Audio { "Audio" } else { "Video" },
        "children": track.items.iter().map(|item| write_item(item, rate)).collect::<Vec<_>>(),
    })
}

fn write_item(item: &Item, rate: RationalTime) -> Value {
    match item {
        Item::Gap(duration) => json!({
            "OTIO_SCHEMA": "Gap.1",
            "metadata": {},
            "name": "",
            "source_range": write_range(RationalTime::ZERO, *duration, rate),
            "effects": [],
            "markers": [],
            "enabled": true,
        }),
        Item::Transition(transition) => {
            let mut prism = Map::new();
            prism.insert(
                "kind".to_owned(),
                Value::String(transition_name(transition.kind).to_owned()),
            );
            json!({
                "OTIO_SCHEMA": "Transition.1",
                "metadata": metadata(prism),
                "name": "",
                "transition_type": "SMPTE_Dissolve",
                "in_offset": write_time(transition.before_cut, rate),
                "out_offset": write_time(transition.after_cut, rate),
            })
        }
        Item::Clip(clip) => write_clip(clip, rate),
    }
}

fn write_clip(clip: &Clip, rate: RationalTime) -> Value {
    let mut effects = Vec::new();
    if clip.held {
        effects.push(json!({
            "OTIO_SCHEMA": "FreezeFrame.1",
            "metadata": {},
            "name": "",
            "effect_name": "FreezeFrame",
            "time_scalar": 0.0,
        }));
    } else if clip.speed != RationalTime::from_integer(1) {
        effects.push(json!({
            "OTIO_SCHEMA": "LinearTimeWarp.1",
            "metadata": {},
            "name": "",
            "effect_name": "LinearTimeWarp",
            "time_scalar": speed_f64(clip.speed),
        }));
    }
    let mut prism = Map::new();
    if let Some(link) = clip.link {
        prism.insert("link".to_owned(), Value::from(link));
    }
    json!({
        "OTIO_SCHEMA": "Clip.2",
        "metadata": metadata(prism),
        "name": clip.name,
        "source_range": write_range(clip.source_start, clip.duration, rate),
        "effects": effects,
        "markers": clip.markers.iter().map(|marker| write_marker(marker, rate)).collect::<Vec<_>>(),
        "enabled": true,
        "media_references": {
            "DEFAULT_MEDIA": {
                "OTIO_SCHEMA": "ExternalReference.1",
                "metadata": {},
                "name": clip.name,
                "available_range": null,
                "target_url": file_url(&clip.path),
            }
        },
        "active_media_reference_key": "DEFAULT_MEDIA",
    })
}

fn write_marker(marker: &Marker, rate: RationalTime) -> Value {
    let mut prism = Map::new();
    prism.insert(
        "color".to_owned(),
        Value::String(color_name(marker.color).to_owned()),
    );
    json!({
        "OTIO_SCHEMA": "Marker.2",
        "metadata": metadata(prism),
        "name": marker.label,
        "color": otio_color(marker.color),
        "marked_range": write_range(marker.time, marker.duration, rate),
        "comment": marker.comment,
    })
}

fn metadata(prism: Map<String, Value>) -> Value {
    let mut metadata = Map::new();
    if !prism.is_empty() {
        metadata.insert("prism".to_owned(), Value::Object(prism));
    }
    Value::Object(metadata)
}

/// Reads an `.otio` document: its timeline, and what it holds that Prism
/// cannot carry. Media paths are as written (a `file:` URL becomes a path);
/// resolving relative ones is the importer's job.
///
/// # Errors
///
/// Returns [`InterchangeError::Malformed`] for a document that is not an
/// OTIO timeline.
pub fn read_otio(text: &str) -> Result<(Timeline, Report), InterchangeError> {
    let document: Value =
        serde_json::from_str(text).map_err(|error| malformed(error.to_string()))?;
    if schema(&document) != "Timeline" {
        return Err(malformed("the document is not a Timeline".to_owned()));
    }
    let mut reader = Reader::default();
    let stack = document
        .get("tracks")
        .filter(|stack| schema(stack) == "Stack")
        .ok_or_else(|| malformed("the timeline has no tracks".to_owned()))?;
    let mut tracks = Vec::new();
    for child in children(stack) {
        if schema(child) == "Track" {
            tracks.push(reader.track(child)?);
        } else {
            reader.nested += 1;
        }
    }
    let markers = reader.markers(stack)?;
    let frame_rate = reader.rate.unwrap_or(RationalTime::from_integer(30));
    let mut report = reader.report();
    if reader.rate.is_none() {
        report.note("The file gives no frame rate; the sequence is 30 fps");
    }
    Ok((
        Timeline {
            name: document
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or("Imported timeline")
                .to_owned(),
            frame_rate,
            markers,
            tracks,
        },
        report,
    ))
}

fn malformed(reason: String) -> InterchangeError {
    InterchangeError::Malformed {
        format: FORMAT,
        reason,
    }
}

/// An object's schema name without its version: `Clip` for `Clip.2`.
fn schema(value: &Value) -> &str {
    value
        .get("OTIO_SCHEMA")
        .and_then(Value::as_str)
        .map_or("", |name| name.split('.').next().unwrap_or(name))
}

fn children(value: &Value) -> &[Value] {
    value
        .get("children")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn prism_field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get("metadata")?.get("prism")?.get(key)
}

/// Counts of what was left out, made into a [`Report`] at the end.
#[derive(Default)]
struct Reader {
    rate: Option<RationalTime>,
    nested: usize,
    references: usize,
    effects: usize,
    disabled: usize,
    reversed: usize,
    clamped: usize,
    held_audio: usize,
}

impl Reader {
    fn report(&self) -> Report {
        let mut report = Report::default();
        report.count(
            self.nested,
            "nested stack or track was",
            "nested stacks and tracks were",
            "left as a gap",
        );
        report.count(
            self.references,
            "clip with no media file was",
            "clips with no media file were",
            "left as a gap",
        );
        report.count(
            self.effects,
            "clip effect was",
            "clip effects were",
            "left out",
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
            self.held_audio,
            "frozen audio clip plays",
            "frozen audio clips play",
            "normally",
        );
        report
    }

    fn time(&mut self, value: Option<&Value>) -> Result<RationalTime, InterchangeError> {
        let value = value.ok_or_else(|| malformed("a time is missing".to_owned()))?;
        let rate = value
            .get("rate")
            .and_then(Value::as_f64)
            .ok_or_else(|| malformed("a time has no rate".to_owned()))?;
        let frames = value
            .get("value")
            .and_then(Value::as_f64)
            .ok_or_else(|| malformed("a time has no value".to_owned()))?;
        let rate = exact_rate(rate, FORMAT)?;
        // Audio times count samples; the first frame-like rate is the
        // sequence's.
        if rate <= RationalTime::from_integer(1000) {
            self.rate.get_or_insert(rate);
        }
        from_frames(frames, rate, FORMAT)
    }

    fn range(&mut self, value: &Value) -> Result<(RationalTime, RationalTime), InterchangeError> {
        let start = self.time(value.get("start_time"))?;
        let duration = self.time(value.get("duration"))?;
        if !duration.is_non_negative() {
            return Err(malformed("a range has a negative duration".to_owned()));
        }
        Ok((start, duration))
    }

    fn track(&mut self, value: &Value) -> Result<Track, InterchangeError> {
        let kind = if value.get("kind").and_then(Value::as_str) == Some("Audio") {
            TrackKind::Audio
        } else {
            TrackKind::Video
        };
        let mut items = Vec::new();
        for child in children(value) {
            items.push(self.item(child, kind)?);
        }
        Ok(Track {
            kind,
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            locked: prism_field(value, "locked")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            items,
        })
    }

    fn item(&mut self, value: &Value, kind: TrackKind) -> Result<Item, InterchangeError> {
        match schema(value) {
            "Transition" => Ok(Item::Transition(Transition {
                before_cut: self.time(value.get("in_offset"))?,
                after_cut: self.time(value.get("out_offset"))?,
                kind: prism_field(value, "kind")
                    .and_then(Value::as_str)
                    .and_then(transition_kind)
                    .filter(|named| is_audio_kind(*named) == (kind == TrackKind::Audio))
                    .unwrap_or(if kind == TrackKind::Audio {
                        TransitionKind::ConstantPower
                    } else {
                        TransitionKind::Dissolve
                    }),
            })),
            "Clip" => self.clip(value, kind),
            "Gap" => Ok(Item::Gap(self.duration(value)?)),
            _ => {
                self.nested += 1;
                Ok(Item::Gap(self.duration(value)?))
            }
        }
    }

    /// How long an item lasts: its range, or for a nested stack or track
    /// with none, how long its children last.
    fn duration(&mut self, value: &Value) -> Result<RationalTime, InterchangeError> {
        if let Some(range) = value.get("source_range").filter(|range| !range.is_null()) {
            return Ok(self.range(range)?.1);
        }
        let mut total = RationalTime::ZERO;
        for child in children(value) {
            if schema(child) == "Transition" {
                continue;
            }
            let length = self.duration(child)?;
            total = if schema(value) == "Stack" {
                total.max(length)
            } else {
                total.checked_add(length)?
            };
        }
        Ok(total)
    }

    fn clip(&mut self, value: &Value, kind: TrackKind) -> Result<Item, InterchangeError> {
        let reference = media_reference(value);
        let range = match value.get("source_range").filter(|range| !range.is_null()) {
            Some(range) => Some(range),
            None => reference
                .and_then(|reference| reference.get("available_range"))
                .filter(|range| !range.is_null()),
        };
        let Some(range) = range else {
            self.references += 1;
            return Ok(Item::Gap(RationalTime::ZERO));
        };
        let (source_start, duration) = self.range(range)?;
        let Some(path) = reference
            .filter(|reference| schema(reference) == "ExternalReference")
            .and_then(|reference| reference.get("target_url"))
            .and_then(Value::as_str)
            .map(path_of_url)
            .filter(|path| !path.is_empty())
        else {
            self.references += 1;
            return Ok(Item::Gap(duration));
        };
        if value.get("enabled").and_then(Value::as_bool) == Some(false) {
            self.disabled += 1;
        }
        let (speed, held) = self.retiming(value, kind)?;
        let mut markers = Vec::new();
        for marker in value
            .get("markers")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            markers.push(self.marker(marker)?);
        }
        Ok(Item::Clip(Clip {
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            path,
            source_start,
            duration,
            speed,
            held,
            markers,
            link: prism_field(value, "link")
                .and_then(Value::as_u64)
                .and_then(|link| u32::try_from(link).ok()),
        }))
    }

    /// A clip's speed and whether it is frozen, from its effects.
    fn retiming(
        &mut self,
        value: &Value,
        kind: TrackKind,
    ) -> Result<(RationalTime, bool), InterchangeError> {
        let mut speed = RationalTime::from_integer(1);
        let mut held = false;
        for effect in value
            .get("effects")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let scalar = effect.get("time_scalar").and_then(Value::as_f64);
            match (schema(effect), scalar) {
                ("FreezeFrame", _) | ("LinearTimeWarp", Some(0.0)) => held = true,
                ("LinearTimeWarp", Some(scalar)) => {
                    let mut factor = scalar;
                    if factor < 0.0 {
                        self.reversed += 1;
                        factor = -factor;
                    }
                    if !(0.1..=10.0).contains(&factor) {
                        self.clamped += 1;
                        factor = factor.clamp(0.1, 10.0);
                    }
                    speed = exact_speed(factor, FORMAT)?;
                }
                _ => self.effects += 1,
            }
        }
        if held && kind == TrackKind::Audio {
            self.held_audio += 1;
            held = false;
        }
        if held {
            speed = RationalTime::from_integer(1);
        }
        Ok((speed, held))
    }

    fn markers(&mut self, value: &Value) -> Result<Vec<Marker>, InterchangeError> {
        let mut markers = Vec::new();
        for marker in value
            .get("markers")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            markers.push(self.marker(marker)?);
        }
        Ok(markers)
    }

    fn marker(&mut self, value: &Value) -> Result<Marker, InterchangeError> {
        let (time, duration) = match value.get("marked_range") {
            Some(range) => self.range(range)?,
            None => (RationalTime::ZERO, RationalTime::ZERO),
        };
        let color = prism_field(value, "color")
            .and_then(Value::as_str)
            .and_then(color_named)
            .unwrap_or_else(|| {
                from_otio_color(value.get("color").and_then(Value::as_str).unwrap_or(""))
            });
        Ok(Marker {
            time,
            duration,
            label: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            comment: value
                .get("comment")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            color,
        })
    }
}

/// The clip's active media reference (`Clip.2`) or its only one (`Clip.1`).
fn media_reference(clip: &Value) -> Option<&Value> {
    if let Some(references) = clip.get("media_references").and_then(Value::as_object) {
        let key = clip
            .get("active_media_reference_key")
            .and_then(Value::as_str)
            .unwrap_or("DEFAULT_MEDIA");
        return references.get(key).or_else(|| references.values().next());
    }
    clip.get("media_reference")
        .filter(|reference| !reference.is_null())
}

/// A path as a `file:` URL, with anything but unreserved characters and `/`
/// percent-encoded. A relative path stays relative.
fn file_url(path: &str) -> String {
    let normalised = path.replace('\\', "/");
    let mut encoded = String::with_capacity(normalised.len());
    for byte in normalised.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    if normalised.starts_with('/') {
        format!("file://{encoded}")
    } else if normalised.as_bytes().get(1) == Some(&b':') {
        format!("file:///{encoded}")
    } else {
        encoded
    }
}

/// The path a `target_url` names: a `file:` URL decoded, or a plain path.
fn path_of_url(url: &str) -> String {
    let Some(rest) = url.strip_prefix("file://") else {
        return percent_decode(url.strip_prefix("file:").unwrap_or(url));
    };
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = percent_decode(rest);
    // file:///C:/clip.mov is C:/clip.mov.
    if path.as_bytes().get(2) == Some(&b':') && path.starts_with('/') {
        path[1..].to_owned()
    } else {
        path
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(byte) = text
                .get(index + 1..index + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

const fn is_audio_kind(kind: TransitionKind) -> bool {
    matches!(
        kind,
        TransitionKind::ConstantPower
            | TransitionKind::ConstantGain
            | TransitionKind::ExponentialFade
    )
}

const TRANSITION_NAMES: [(TransitionKind, &str); 9] = [
    (TransitionKind::Dissolve, "dissolve"),
    (TransitionKind::DipToBlack, "dip_to_black"),
    (TransitionKind::DipToWhite, "dip_to_white"),
    (TransitionKind::Wipe, "wipe"),
    (TransitionKind::Push, "push"),
    (TransitionKind::Slide, "slide"),
    (TransitionKind::ConstantPower, "constant_power"),
    (TransitionKind::ConstantGain, "constant_gain"),
    (TransitionKind::ExponentialFade, "exponential_fade"),
];

fn transition_name(kind: TransitionKind) -> &'static str {
    TRANSITION_NAMES
        .iter()
        .find(|(named, _)| *named == kind)
        .map_or("dissolve", |(_, name)| name)
}

fn transition_kind(name: &str) -> Option<TransitionKind> {
    TRANSITION_NAMES
        .iter()
        .find(|(_, named)| *named == name)
        .map(|(kind, _)| *kind)
}

/// Prism's colours, OTIO's nearest colour, and Prism's own name for each.
const COLORS: [(MarkerColor, &str, &str); 8] = [
    (MarkerColor::Amber, "ORANGE", "amber"),
    (MarkerColor::Red, "RED", "red"),
    (MarkerColor::Rose, "PINK", "rose"),
    (MarkerColor::Violet, "PURPLE", "violet"),
    (MarkerColor::Blue, "BLUE", "blue"),
    (MarkerColor::Cyan, "CYAN", "cyan"),
    (MarkerColor::Green, "GREEN", "green"),
    (MarkerColor::Yellow, "YELLOW", "yellow"),
];

fn otio_color(color: MarkerColor) -> &'static str {
    COLORS
        .iter()
        .find(|(named, _, _)| *named == color)
        .map_or("ORANGE", |(_, otio, _)| otio)
}

fn color_name(color: MarkerColor) -> &'static str {
    COLORS
        .iter()
        .find(|(named, _, _)| *named == color)
        .map_or("amber", |(_, _, name)| name)
}

fn color_named(name: &str) -> Option<MarkerColor> {
    COLORS
        .iter()
        .find(|(_, _, named)| *named == name)
        .map(|(color, _, _)| *color)
}

fn from_otio_color(name: &str) -> MarkerColor {
    match name {
        "MAGENTA" => MarkerColor::Rose,
        _ => COLORS
            .iter()
            .find(|(_, otio, _)| *otio == name)
            .map_or(MarkerColor::Amber, |(color, _, _)| *color),
    }
}

#[cfg(test)]
#[path = "otio_tests.rs"]
mod tests;

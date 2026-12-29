//! Walking FCPXML storylines into lane segments, and the segments into
//! tracks.

use super::{Lane, Node, Reader, Segment, malformed, time, time_or_zero};
use crate::InterchangeError;
use crate::fcpxml::{LINK_KEY, TRANSITION_NAMES};
use crate::model::{Clip, Item, Marker, Track, Transition};
use prism_project::{MarkerColor, TrackKind, TransitionKind};
use prism_timeline::RationalTime;

/// Elements that play media Prism can place.
const MEDIA: [&str; 4] = ["asset-clip", "clip", "video", "audio"];

/// Elements that take time on a storyline but Prism cannot place.
const UNSUPPORTED: [&str; 7] = [
    "ref-clip",
    "sync-clip",
    "mc-clip",
    "title",
    "audition",
    "caption",
    "spine",
];

/// What one storyline element becomes.
enum Placed {
    Gap,
    Media {
        clip: Clip,
        picture: bool,
        sound: bool,
    },
}

const fn is_audio_kind(kind: TransitionKind) -> bool {
    matches!(
        kind,
        TransitionKind::ConstantPower
            | TransitionKind::ConstantGain
            | TransitionKind::ExponentialFade
    )
}

impl Reader {
    /// Places a storyline's elements from `start` on `lane`; lane 0 is the
    /// primary storyline.
    pub(super) fn storyline(
        &mut self,
        spine: &Node,
        start: RationalTime,
        lane: i32,
        primary: bool,
    ) -> Result<(), InterchangeError> {
        let nodes: Vec<&Node> = spine.children.iter().collect();
        self.run(&nodes, start, lane, primary, spine.get("name"))
    }

    fn run(
        &mut self,
        nodes: &[&Node],
        start: RationalTime,
        lane: i32,
        primary: bool,
        name: Option<&str>,
    ) -> Result<(), InterchangeError> {
        let audio_lane = lane < 0;
        let (mut items, mut sound) = (Vec::new(), Vec::new());
        let mut at = start;
        // Where the last element ended, in the storyline's own times.
        let mut cut: Option<RationalTime> = None;
        let (mut clips, mut disabled) = (0, 0);
        for node in nodes {
            if node.name == "transition" {
                let transition = transition(node, cut, audio_lane)?;
                items.push(Item::Transition(transition));
                sound.push(Item::Transition(Transition {
                    kind: TransitionKind::ConstantPower,
                    ..transition
                }));
                continue;
            }
            if !MEDIA.contains(&node.name.as_str())
                && !UNSUPPORTED.contains(&node.name.as_str())
                && node.name != "gap"
            {
                continue;
            }
            let duration = time(
                node.get("duration")
                    .ok_or_else(|| malformed(format!("a {} has no duration", node.name)))?,
            )?;
            let own_start = time_or_zero(node, "start")?;
            self.anchored(node, at, own_start)?;
            match self.placed(node, audio_lane, own_start, duration)? {
                Placed::Gap => {
                    if node.name == "gap" {
                        self.gap_markers(node, at, own_start, primary)?;
                    }
                    items.push(Item::Gap(duration));
                    sound.push(Item::Gap(duration));
                }
                Placed::Media {
                    mut clip,
                    picture,
                    sound: carries_sound,
                } => {
                    clips += 1;
                    disabled += usize::from(node.get("enabled") == Some("0"));
                    if picture && carries_sound && clip.link.is_none() {
                        clip.link = Some(self.next_link);
                        self.next_link += 1;
                    }
                    let mut heard = clip.clone();
                    heard.held = false;
                    items.push(if picture || audio_lane {
                        Item::Clip(clip)
                    } else {
                        Item::Gap(duration)
                    });
                    sound.push(if carries_sound && !audio_lane {
                        Item::Clip(heard)
                    } else {
                        Item::Gap(duration)
                    });
                }
            }
            at = at.checked_add(duration)?;
            cut = match node.get("offset") {
                Some(offset) => Some(time(offset)?.checked_add(duration)?),
                None => cut.map(|cut| cut.checked_add(duration)).transpose()?,
            };
        }
        let name = name.map(str::to_owned);
        if audio_lane {
            let depth = lane.unsigned_abs();
            self.place(
                Lane::Audio(depth),
                segment(start, items, name, clips, disabled),
            );
            return Ok(());
        }
        if sound.iter().any(|item| matches!(item, Item::Clip(_))) {
            self.place(Lane::PictureSound(lane), segment(start, sound, None, 0, 0));
        }
        self.place(
            Lane::Video(lane),
            segment(start, items, name, clips, disabled),
        );
        Ok(())
    }

    /// Clips and storylines connected to `parent` on lanes of their own;
    /// their offsets are in the parent's own time, which `parent_start`
    /// begins at `parent_at` on the sequence.
    fn anchored(
        &mut self,
        parent: &Node,
        parent_at: RationalTime,
        parent_start: RationalTime,
    ) -> Result<(), InterchangeError> {
        for child in &parent.children {
            let Some(lane) = child.get("lane").and_then(|lane| lane.parse::<i32>().ok()) else {
                continue;
            };
            if lane == 0 {
                continue;
            }
            let offset = time_or_zero(child, "offset")?;
            let at = parent_at
                .checked_add(offset.checked_sub(parent_start)?)?
                .max(RationalTime::ZERO);
            if child.name == "spine" {
                self.storyline(child, at, lane, false)?;
            } else {
                self.run(&[child], at, lane, false, None)?;
            }
        }
        Ok(())
    }

    /// Markers on a gap: sequence markers on the primary storyline.
    fn gap_markers(
        &mut self,
        node: &Node,
        at: RationalTime,
        own_start: RationalTime,
        primary: bool,
    ) -> Result<(), InterchangeError> {
        for child in &node.children {
            if child.name != "marker" && child.name != "chapter-marker" {
                continue;
            }
            if !primary {
                self.lane_markers += 1;
                continue;
            }
            let mut marker = marker(child)?;
            marker.time = at.checked_add(marker.time.checked_sub(own_start)?)?;
            self.markers.push(marker);
        }
        Ok(())
    }

    /// What `node` becomes: a clip of a known file, or a gap.
    fn placed(
        &mut self,
        node: &Node,
        audio_lane: bool,
        own_start: RationalTime,
        duration: RationalTime,
    ) -> Result<Placed, InterchangeError> {
        if node.name == "gap" {
            return Ok(Placed::Gap);
        }
        if UNSUPPORTED.contains(&node.name.as_str()) {
            self.unsupported += 1;
            return Ok(Placed::Gap);
        }
        // A `clip` plays the `video` or `audio` inside it, placed at that
        // element's offset in the clip's own time.
        let (media, shift) = if node.name == "clip" {
            let Some(inner) = node.children.iter().find(|child| {
                (child.name == "video" || child.name == "audio") && child.get("lane").is_none()
            }) else {
                self.unsupported += 1;
                return Ok(Placed::Gap);
            };
            let shift =
                time_or_zero(inner, "start")?.checked_sub(time_or_zero(inner, "offset")?)?;
            (inner, shift)
        } else {
            (node, RationalTime::ZERO)
        };
        let Some(asset) = media.get("ref").and_then(|id| self.assets.get(id)) else {
            self.missing += 1;
            return Ok(Placed::Gap);
        };
        let (path, has_audio) = (asset.path.clone(), asset.has_audio);
        let (mut picture, mut sound) = match (media.name.as_str(), node.get("srcEnable")) {
            ("audio", _) | (_, Some("audio")) => (false, true),
            ("video", _) | (_, Some("video")) => (true, false),
            // A `clip`'s sound comes as connected `audio` of its own.
            _ => (true, has_audio && node.name == "asset-clip"),
        };
        if audio_lane {
            (picture, sound) = (false, true);
        }
        let (source_start, speed, mut held) = self.retiming(node, own_start, shift)?;
        if held && !picture {
            self.held_audio += 1;
            held = false;
        }
        let mut markers = Vec::new();
        if !held {
            for child in &node.children {
                if child.name == "marker" || child.name == "chapter-marker" {
                    let mut marker = marker(child)?;
                    let offset = marker
                        .time
                        .checked_sub(own_start)?
                        .checked_mul_ratio(speed, RationalTime::from_integer(1))?;
                    marker.time = source_start.checked_add(offset)?;
                    markers.push(marker);
                }
            }
        }
        let link = node
            .child("metadata")
            .and_then(|metadata| {
                metadata
                    .children
                    .iter()
                    .find(|md| md.get("key") == Some(LINK_KEY))
            })
            .and_then(|md| md.get("value"))
            .and_then(|value| value.parse().ok());
        let name = node.get("name").map_or_else(
            || {
                std::path::Path::new(&path)
                    .file_name()
                    .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
            },
            str::to_owned,
        );
        Ok(Placed::Media {
            clip: Clip {
                name,
                path,
                source_start,
                duration,
                speed,
                held,
                markers,
                link,
                enabled: node.get("enabled") != Some("0"),
            },
            picture,
            sound,
        })
    }

    /// The source time a clip starts at, its speed and whether it holds a
    /// frame, from its `timeMap` (clip time to source time).
    fn retiming(
        &mut self,
        node: &Node,
        own_start: RationalTime,
        shift: RationalTime,
    ) -> Result<(RationalTime, RationalTime, bool), InterchangeError> {
        let normal = RationalTime::from_integer(1);
        let points = node
            .child("timeMap")
            .map(|map| {
                map.children
                    .iter()
                    .filter(|point| point.name == "timept")
                    .map(|point| Ok((time_or_zero(point, "time")?, time_or_zero(point, "value")?)))
                    .collect::<Result<Vec<_>, InterchangeError>>()
            })
            .transpose()?
            .unwrap_or_default();
        let (Some(&(first_time, first_value)), Some(&(last_time, last_value))) =
            (points.first(), points.last())
        else {
            return Ok((own_start.checked_add(shift)?, normal, false));
        };
        if points.iter().all(|(_, value)| *value == first_value) {
            return Ok((first_value.checked_add(shift)?, normal, true));
        }
        let span = last_time.checked_sub(first_time)?;
        if !span.is_positive() {
            return Ok((first_value.checked_add(shift)?, normal, true));
        }
        let mut speed = normal.checked_mul_ratio(last_value.checked_sub(first_value)?, span)?;
        let straight = points.iter().all(|&(at, value)| {
            at.checked_sub(first_time)
                .and_then(|offset| offset.checked_mul_ratio(speed, normal))
                .and_then(|offset| first_value.checked_add(offset))
                .is_ok_and(|expected| expected == value)
        });
        self.varying += usize::from(!straight);
        let source_start = own_start
            .checked_sub(first_time)?
            .checked_mul_ratio(speed, normal)?
            .checked_add(first_value)?
            .checked_add(shift)?;
        if speed.is_negative() {
            self.reversed += 1;
            speed = speed.checked_abs()?;
        }
        let lowest = RationalTime::new(1, 10)?;
        let highest = RationalTime::from_integer(10);
        if speed < lowest || speed > highest {
            self.clamped += 1;
            speed = speed.clamp(lowest, highest);
        }
        Ok((source_start.max(RationalTime::ZERO), speed, false))
    }

    /// The lanes' segments as tracks: video lanes upward, then the sound of
    /// picture clips, then audio lanes downward. Overlapping segments on a
    /// lane spill onto another track; a track with no clips is left out.
    pub(super) fn tracks(&mut self) -> Result<Vec<Track>, InterchangeError> {
        let mut tracks = Vec::new();
        let (mut videos, mut audios) = (0, 0);
        for (lane, mut segments) in std::mem::take(&mut self.segments) {
            segments.sort_by_key(|segment| segment.start);
            let kind = match lane {
                Lane::Video(_) => TrackKind::Video,
                Lane::PictureSound(_) | Lane::Audio(_) => TrackKind::Audio,
            };
            let mut built: Vec<Built> = Vec::new();
            for segment in segments {
                let length = segment
                    .items
                    .iter()
                    .try_fold(RationalTime::ZERO, |sum, item| {
                        sum.checked_add(item.duration())
                    })?;
                let free = built.iter().position(|track| track.end <= segment.start);
                let index = free.unwrap_or_else(|| {
                    built.push(Built {
                        end: RationalTime::ZERO,
                        items: Vec::new(),
                        name: None,
                        clips: 0,
                        disabled: 0,
                    });
                    built.len() - 1
                });
                let track = &mut built[index];
                if segment.start > track.end {
                    track
                        .items
                        .push(Item::Gap(segment.start.checked_sub(track.end)?));
                }
                track.items.extend(segment.items);
                track.end = segment.start.checked_add(length)?;
                track.name = track.name.take().or(segment.name);
                track.clips += segment.clips;
                track.disabled += segment.disabled;
            }
            for track in built {
                let Some(items) = tidy(&track.items) else {
                    continue;
                };
                // Every clip off is how a hidden track is written (FCPXML
                // has no track switch): the track is off and its clips on.
                let off = track.clips > 0 && track.disabled == track.clips;
                let mut items = items;
                if off {
                    for item in &mut items {
                        if let Item::Clip(clip) = item {
                            clip.enabled = true;
                        }
                    }
                }
                let default = if kind == TrackKind::Audio {
                    audios += 1;
                    format!("A{audios}")
                } else {
                    videos += 1;
                    format!("V{videos}")
                };
                tracks.push(Track {
                    kind,
                    name: track.name.unwrap_or(default),
                    enabled: !off,
                    locked: false,
                    items,
                });
            }
        }
        Ok(tracks)
    }
}

struct Built {
    end: RationalTime,
    items: Vec<Item>,
    name: Option<String>,
    clips: usize,
    disabled: usize,
}

fn segment(
    start: RationalTime,
    items: Vec<Item>,
    name: Option<String>,
    clips: usize,
    disabled: usize,
) -> Segment {
    Segment {
        start,
        items,
        name,
        clips,
        disabled,
    }
}

/// A track's items with neighbouring gaps joined, trailing gaps and
/// transitions not between two clips removed; `None` with no clips.
fn tidy(items: &[Item]) -> Option<Vec<Item>> {
    let mut tidied: Vec<Item> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match item {
            Item::Gap(duration) if duration.is_zero() => {}
            Item::Gap(duration) => {
                if let Some(Item::Gap(previous)) = tidied.last_mut() {
                    *previous = previous.checked_add(*duration).unwrap_or(*previous);
                } else {
                    tidied.push(item.clone());
                }
            }
            Item::Transition(_) => {
                let before = matches!(tidied.last(), Some(Item::Clip(_)));
                let after = matches!(items.get(index + 1), Some(Item::Clip(_)));
                if before && after {
                    tidied.push(item.clone());
                }
            }
            Item::Clip(_) => tidied.push(item.clone()),
        }
    }
    while matches!(tidied.last(), Some(Item::Gap(_))) {
        tidied.pop();
    }
    tidied
        .iter()
        .any(|item| matches!(item, Item::Clip(_)))
        .then_some(tidied)
}

/// A transition from its offset (where it starts, in the storyline's own
/// times) and the cut before it; centred when the offset says nothing
/// usable.
fn transition(
    node: &Node,
    cut: Option<RationalTime>,
    audio_lane: bool,
) -> Result<Transition, InterchangeError> {
    let duration = time(
        node.get("duration")
            .ok_or_else(|| malformed("a transition has no duration"))?,
    )?;
    let centred = duration.checked_div_i64(2)?;
    let before = match (cut, node.get("offset")) {
        (Some(cut), Some(offset)) => cut
            .checked_sub(time(offset)?)
            .ok()
            .filter(|before| before.is_non_negative() && *before <= duration)
            .unwrap_or(centred),
        _ => centred,
    };
    let named = node.get("name").and_then(|name| {
        TRANSITION_NAMES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(kind, _)| *kind)
    });
    let kind = match named {
        Some(kind) if is_audio_kind(kind) == audio_lane => kind,
        _ if audio_lane => TransitionKind::ConstantPower,
        _ => TransitionKind::Dissolve,
    };
    Ok(Transition {
        before_cut: before,
        after_cut: duration.checked_sub(before)?,
        kind,
    })
}

fn marker(node: &Node) -> Result<Marker, InterchangeError> {
    Ok(Marker {
        time: time_or_zero(node, "start")?,
        duration: time_or_zero(node, "duration")?,
        label: node.get("value").unwrap_or_default().to_owned(),
        comment: node.get("note").unwrap_or_default().to_owned(),
        color: MarkerColor::default(),
    })
}

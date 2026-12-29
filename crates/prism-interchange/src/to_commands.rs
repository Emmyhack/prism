//! A neutral [`Timeline`] as the engine commands that build it as a new
//! sequence, run as one undoable transaction by the caller.

use crate::model::{Clip, Item, Marker, Timeline, Track};
use crate::{InterchangeError, Report};
use prism_commands::{Command, SourceMarkerCommand};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_project::{
    MarkerColor, Project, SequenceCanvas, TrackKind, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::path::Path;

/// What importing a timeline does.
#[derive(Debug)]
pub struct ImportPlan {
    /// The new sequence.
    pub sequence_id: SequenceId,
    /// The commands that build it, in order.
    pub commands: Vec<Command>,
    /// What the file held that was left out or changed.
    pub report: Report,
}

/// The commands that build `timeline` in `project` as a new sequence.
/// Media already in the project is reused by path; other files are added,
/// relative paths resolved against `folder` (the file's own folder), and
/// any not found is added offline and noted in the report.
///
/// # Errors
///
/// Returns [`InterchangeError::Time`] for a time out of range.
pub fn import_commands(
    project: &Project,
    timeline: &Timeline,
    folder: Option<&Path>,
) -> Result<ImportPlan, InterchangeError> {
    let sequence_id = SequenceId::new();
    let mut builder = Builder {
        project,
        folder,
        sequence_id,
        commands: vec![
            Command::CreateSequence {
                id: sequence_id,
                name: timeline.name.clone(),
            },
            Command::SetSequenceFrameRate {
                sequence_id,
                frame_rate: timeline.frame_rate,
            },
            Command::SetSequenceTimecode {
                sequence_id,
                drop_frame: timeline.drop_frame
                    && prism_timeline::Timecode::allows_drop_frame(timeline.frame_rate),
            },
        ],
        last: Vec::new(),
        media: BTreeMap::new(),
        offline: 0,
        dropped_transitions: 0,
        centred: 0,
        moved: 0,
        source_markers: Vec::new(),
        links: BTreeMap::new(),
        disabled: Vec::new(),
    };
    if let Some(canvas) = timeline
        .canvas
        .and_then(|(width, height)| SequenceCanvas::new(width, height).ok())
    {
        builder.commands.push(Command::SetSequenceCanvas {
            sequence_id,
            canvas,
        });
    }
    for track in &timeline.tracks {
        builder.track(track)?;
    }
    for marker in &timeline.markers {
        let id = MarkerId::new();
        builder.commands.push(Command::AddMarker {
            sequence_id,
            id,
            time: marker.time,
            label: marker.label.clone(),
        });
        builder.marker_details(id, marker);
    }
    builder.link_clips();
    if !builder.disabled.is_empty() {
        // Before tracks lock, which would refuse it.
        builder.commands.push(Command::SetClipsEnabled {
            sequence_id,
            clip_ids: std::mem::take(&mut builder.disabled),
            enabled: false,
        });
    }
    let mut report = Report::default();
    report.count(
        builder.offline,
        "media file was not found and is",
        "media files were not found and are",
        "offline: relink them",
    );
    report.count(
        builder.dropped_transitions,
        "transition not between two clips, or longer than one, was",
        "transitions not between two clips, or longer than one, were",
        "left out",
    );
    report.count(
        builder.moved,
        "transition now starts",
        "transitions now start",
        "at its cut: the incoming clip has too little media before it",
    );
    report.count(
        builder.centred,
        "off-centre transition was",
        "off-centre transitions were",
        "centred on its cut",
    );
    let mut commands = builder.commands;
    commands.append(&mut builder.last);
    Ok(ImportPlan {
        sequence_id,
        commands,
        report,
    })
}

struct Builder<'a> {
    project: &'a Project,
    folder: Option<&'a Path>,
    sequence_id: SequenceId,
    commands: Vec<Command>,
    /// Commands that must come after every edit: locking tracks.
    last: Vec<Command>,
    media: BTreeMap<String, MediaAssetId>,
    offline: usize,
    dropped_transitions: usize,
    centred: usize,
    moved: usize,
    source_markers: Vec<(MediaAssetId, RationalTime, String)>,
    links: BTreeMap<u32, Vec<(TrackId, ClipId)>>,
    /// Clips the file has switched off (#684).
    disabled: Vec<ClipId>,
}

impl Builder<'_> {
    fn track(&mut self, track: &Track) -> Result<(), InterchangeError> {
        let track_id = TrackId::new();
        let sequence_id = self.sequence_id;
        self.commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind: track.kind,
        });
        let mut at = RationalTime::ZERO;
        let mut previous: Option<ClipId> = None;
        let mut pending: Option<(ClipId, RationalTime, crate::Transition)> = None;
        let mut previous_duration = RationalTime::ZERO;
        for item in &track.items {
            match item {
                Item::Gap(duration) => {
                    at = at.checked_add(*duration)?;
                    if duration.is_positive() {
                        previous = None;
                        self.dropped_transitions += usize::from(pending.take().is_some());
                    }
                }
                Item::Transition(transition) => match previous {
                    Some(outgoing) if pending.is_none() => {
                        pending = Some((outgoing, previous_duration, *transition));
                    }
                    _ => self.dropped_transitions += 1,
                },
                Item::Clip(clip) => {
                    let id = self.clip(track_id, track.kind, at, clip)?;
                    at = at.checked_add(clip.duration)?;
                    if let Some((outgoing, outgoing_duration, transition)) = pending.take() {
                        let incoming = (id, clip);
                        self.transition(
                            (outgoing, outgoing_duration),
                            incoming,
                            transition,
                            track.kind,
                        )?;
                    }
                    previous = Some(id);
                    previous_duration = clip.duration;
                }
            }
        }
        self.dropped_transitions += usize::from(pending.is_some());
        if !track.enabled {
            self.commands.push(if track.kind == TrackKind::Audio {
                Command::SetTrackMuted {
                    sequence_id,
                    track_id,
                    muted: true,
                }
            } else {
                Command::SetTrackVisible {
                    sequence_id,
                    track_id,
                    visible: false,
                }
            });
        }
        if track.locked {
            self.last.push(Command::SetTrackLocked {
                sequence_id,
                track_id,
                locked: true,
            });
        }
        Ok(())
    }

    fn clip(
        &mut self,
        track_id: TrackId,
        kind: TrackKind,
        at: RationalTime,
        clip: &Clip,
    ) -> Result<ClipId, InterchangeError> {
        let media_id = self.media(&clip.path);
        let id = ClipId::new();
        let normal = RationalTime::from_integer(1);
        let source_duration = if clip.held {
            clip.duration
        } else {
            clip.duration.checked_mul_ratio(clip.speed, normal)?
        };
        let sequence_id = self.sequence_id;
        self.commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: at,
            source_start: clip.source_start,
            source_duration,
        });
        if !clip.enabled {
            self.disabled.push(id);
        }
        if !clip.held && clip.speed != normal {
            self.commands.push(Command::SetClipSpeed {
                sequence_id,
                track_id,
                clip_id: id,
                speed: clip.speed,
            });
        }
        if clip.held && kind == TrackKind::Video {
            self.commands.push(Command::SetClipHold {
                sequence_id,
                track_id,
                clip_id: id,
                hold: Some(clip.source_start),
            });
        }
        for marker in &clip.markers {
            self.source_marker(media_id, marker);
        }
        if let Some(link) = clip.link {
            self.links.entry(link).or_default().push((track_id, id));
        }
        Ok(id)
    }

    /// Adds `transition` between the clips, if Prism can play it: it must
    /// fit within both, and the incoming clip must have the media it shows
    /// before the cut, or the transition moves to start at the cut.
    fn transition(
        &mut self,
        (outgoing, outgoing_duration): (ClipId, RationalTime),
        (incoming, clip): (ClipId, &Clip),
        transition: crate::Transition,
        kind: TrackKind,
    ) -> Result<(), InterchangeError> {
        let (mut before, mut after) = (transition.before_cut, transition.after_cut);
        let speed = if clip.held {
            RationalTime::from_integer(1)
        } else {
            clip.speed
        };
        let preroll = before.checked_mul_ratio(speed, RationalTime::from_integer(1))?;
        if preroll > clip.source_start {
            self.moved += 1;
            after = before.checked_add(after)?;
            before = RationalTime::ZERO;
        }
        if before > outgoing_duration || after > clip.duration {
            self.dropped_transitions += 1;
            return Ok(());
        }
        let (duration, alignment) = if before.is_zero() {
            (after, TransitionAlignment::StartAtCut)
        } else if after.is_zero() {
            (before, TransitionAlignment::EndAtCut)
        } else {
            if before != after {
                self.centred += 1;
            }
            (before.checked_add(after)?, TransitionAlignment::Centered)
        };
        if !duration.is_positive() {
            self.dropped_transitions += 1;
            return Ok(());
        }
        let audio_kind = matches!(
            transition.kind,
            TransitionKind::ConstantPower
                | TransitionKind::ConstantGain
                | TransitionKind::ExponentialFade
        );
        let kind = match (kind == TrackKind::Audio, audio_kind) {
            (true, false) => TransitionKind::ConstantPower,
            (false, true) => TransitionKind::Dissolve,
            _ => transition.kind,
        };
        self.commands.push(Command::AddTransition {
            sequence_id: self.sequence_id,
            id: TransitionId::new(),
            outgoing_clip: outgoing,
            incoming_clip: incoming,
            duration,
            alignment,
            kind,
        });
        Ok(())
    }

    /// The media asset for `path`: one already in the project or added by
    /// this import, or a new one.
    fn media(&mut self, path: &str) -> MediaAssetId {
        let resolved = match self.folder {
            Some(folder) if Path::new(path).is_relative() => {
                folder.join(path).to_string_lossy().into_owned()
            }
            _ => path.to_owned(),
        };
        if let Some(id) = self.media.get(&resolved) {
            return *id;
        }
        let existing = self
            .project
            .media
            .values()
            .find(|asset| asset.source_path == resolved)
            .map(|asset| asset.id);
        let id = existing.unwrap_or_else(|| {
            let id = MediaAssetId::new();
            if !Path::new(&resolved).exists() {
                self.offline += 1;
            }
            self.commands.push(Command::ImportMedia {
                id,
                source_path: resolved.clone(),
            });
            id
        });
        self.media.insert(resolved, id);
        id
    }

    fn source_marker(&mut self, media_id: MediaAssetId, marker: &Marker) {
        let known = self.project.source_markers().into_iter().any(|existing| {
            existing.media_id == media_id
                && existing.time == marker.time
                && existing.label == marker.label
        }) || self.source_markers.iter().any(|(media, time, label)| {
            *media == media_id && *time == marker.time && *label == marker.label
        });
        if known || !marker.time.is_non_negative() {
            return;
        }
        self.source_markers
            .push((media_id, marker.time, marker.label.clone()));
        let id = MarkerId::new();
        self.commands
            .push(Command::SourceMarker(SourceMarkerCommand::Add {
                id,
                media_id,
                time: marker.time,
                label: marker.label.clone(),
            }));
        self.marker_details(id, marker);
    }

    fn marker_details(&mut self, marker_id: MarkerId, marker: &Marker) {
        if marker.duration.is_positive() {
            self.commands.push(Command::SetMarkerDuration {
                marker_id,
                duration: marker.duration,
            });
        }
        if !marker.comment.is_empty() {
            self.commands.push(Command::SetMarkerComment {
                marker_id,
                comment: marker.comment.clone(),
            });
        }
        if marker.color != MarkerColor::default() {
            self.commands.push(Command::SetMarkerColor {
                marker_id,
                color: marker.color,
            });
        }
    }

    /// Links each group of clips on different tracks.
    fn link_clips(&mut self) {
        for members in std::mem::take(&mut self.links).into_values() {
            let mut tracks: Vec<TrackId> = members.iter().map(|(track, _)| *track).collect();
            tracks.sort_unstable();
            tracks.dedup();
            if members.len() < 2 || tracks.len() != members.len() {
                continue;
            }
            self.commands.push(Command::LinkClips {
                sequence_id: self.sequence_id,
                link_id: LinkId::new(),
                clip_ids: members.into_iter().map(|(_, clip)| clip).collect(),
            });
        }
    }
}

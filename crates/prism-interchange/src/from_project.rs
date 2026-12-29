//! A Prism sequence as a neutral [`Timeline`], with a [`Report`] of what
//! interchange cannot carry.

use crate::model::{Clip, Item, Marker, Timeline, Track, Transition};
use crate::{InterchangeError, Report};
use prism_core::{ClipId, SequenceId};
use prism_project::{
    ClipBlendMode, ClipFades, ClipTransform, Project, Sequence, TrackAudio, TrackKind,
    TransitionKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;

/// `sequence_id` of `project` as a [`Timeline`], and what it leaves out.
///
/// # Errors
///
/// Returns [`InterchangeError::SequenceNotFound`] for a missing sequence and
/// [`InterchangeError::Time`] for a time out of range.
pub fn timeline_from_project(
    project: &Project,
    sequence_id: SequenceId,
) -> Result<(Timeline, Report), InterchangeError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(InterchangeError::SequenceNotFound)?;
    let frame_rate = project
        .sequence_frame_rate(sequence_id)
        .ok_or(InterchangeError::SequenceNotFound)?;
    let mut report = Report::default();
    let links = link_numbers(project, sequence_id);
    let (mut video, mut audio) = (0, 0);
    let mut tracks = Vec::with_capacity(sequence.tracks.len());
    for track in &sequence.tracks {
        let name = if track.kind == TrackKind::Audio {
            audio += 1;
            format!("A{audio}")
        } else {
            video += 1;
            format!("V{video}")
        };
        tracks.push(Track {
            kind: track.kind,
            enabled: if track.kind == TrackKind::Audio {
                !track.muted
            } else {
                track.visible
            },
            locked: track.locked,
            items: track_items(project, sequence, track, &links, &mut report)?,
            name,
        });
    }
    note_left_out(project, sequence, &mut report);
    let markers = sequence
        .markers
        .iter()
        .map(|marker| Marker {
            time: marker.time,
            duration: project.marker_duration(marker.id),
            label: marker.label.clone(),
            comment: project.marker_comment(marker.id).to_owned(),
            color: project.marker_color(marker.id),
        })
        .collect();
    Ok((
        Timeline {
            name: sequence.name.clone(),
            frame_rate,
            drop_frame: project
                .sequence_timecode(sequence_id)
                .is_some_and(|timecode| timecode.is_drop_frame()),
            canvas: project
                .sequence_canvas(sequence_id)
                .map(|canvas| (canvas.width, canvas.height)),
            markers,
            tracks,
        },
        report,
    ))
}

/// A small number for each link group in the sequence, by clip.
fn link_numbers(project: &Project, sequence_id: SequenceId) -> BTreeMap<ClipId, u32> {
    let mut numbers = BTreeMap::new();
    for (number, link) in (1_u32..).zip(
        project
            .clip_links()
            .filter(|link| link.sequence_id == sequence_id),
    ) {
        for clip in &link.clips {
            numbers.insert(*clip, number);
        }
    }
    numbers
}

/// One track's clips in time order, with gaps between them and the
/// sequence's transitions between neighbours.
fn track_items(
    project: &Project,
    sequence: &Sequence,
    track: &prism_project::Track,
    links: &BTreeMap<ClipId, u32>,
    report: &mut Report,
) -> Result<Vec<Item>, InterchangeError> {
    let mut clips: Vec<&prism_project::Clip> = track.clips.iter().collect();
    clips.sort_by_key(|clip| clip.timeline_start);
    let mut items = Vec::new();
    let mut at = RationalTime::ZERO;
    let mut previous: Option<ClipId> = None;
    let (mut nests, mut adjustments) = (0, 0);
    for clip in clips {
        let duration = clip.timeline_duration()?;
        if clip.timeline_start > at {
            items.push(Item::Gap(clip.timeline_start.checked_sub(at)?));
            previous = None;
        }
        at = clip.timeline_start.checked_add(duration)?;
        let Some(media) = project.media.get(&clip.media_id) else {
            items.push(Item::Gap(duration));
            previous = None;
            continue;
        };
        if media.is_nested_sequence() || media.is_adjustment_layer() {
            if media.is_nested_sequence() {
                nests += 1;
            } else {
                adjustments += 1;
            }
            items.push(Item::Gap(duration));
            previous = None;
            continue;
        }
        if let Some(transition) = previous.and_then(|outgoing| {
            sequence.transitions.iter().find(|transition| {
                transition.outgoing_clip == outgoing && transition.incoming_clip == clip.id
            })
        }) {
            let handles = transition.handles()?;
            items.push(Item::Transition(Transition {
                before_cut: handles.before_cut,
                after_cut: handles.after_cut,
                kind: transition.kind,
            }));
        }
        let hold = project.clip_hold(clip.id);
        items.push(Item::Clip(Clip {
            name: file_name(&media.source_path),
            path: media.source_path.clone(),
            source_start: hold.unwrap_or(clip.source_start),
            duration,
            speed: clip.speed,
            held: hold.is_some(),
            markers: clip_markers(project, clip, hold.is_some())?,
            link: links.get(&clip.id).copied(),
            enabled: project.clip_enabled(clip.id),
        }));
        previous = Some(clip.id);
    }
    report.count(
        nests,
        "nested sequence clip",
        "nested sequence clips",
        "left as a gap: export the nested sequence on its own",
    );
    report.count(
        adjustments,
        "adjustment layer was",
        "adjustment layers were",
        "left as a gap",
    );
    Ok(items)
}

/// The source markers of the clip's media that fall within what it shows.
fn clip_markers(
    project: &Project,
    clip: &prism_project::Clip,
    held: bool,
) -> Result<Vec<Marker>, InterchangeError> {
    if held {
        return Ok(Vec::new());
    }
    let end = clip.source_start.checked_add(clip.source_duration)?;
    Ok(project
        .source_markers()
        .into_iter()
        .filter(|marker| {
            marker.media_id == clip.media_id
                && marker.time >= clip.source_start
                && marker.time < end
        })
        .map(|marker| Marker {
            time: marker.time,
            duration: project.marker_duration(marker.id),
            label: marker.label.clone(),
            comment: project.marker_comment(marker.id).to_owned(),
            color: project.marker_color(marker.id),
        })
        .collect())
}

/// A path's last part, for a clip's name.
fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Notes what the sequence uses that interchange does not carry.
fn note_left_out(project: &Project, sequence: &Sequence, report: &mut Report) {
    let clips: Vec<&prism_project::Clip> = sequence
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .collect();
    let count = |keep: &dyn Fn(&prism_project::Clip) -> bool| {
        clips.iter().filter(|clip| keep(clip)).count()
    };
    report.count(
        count(&|clip| !project.clip_effects(clip.id).is_empty()),
        "clip's effects and masks were",
        "clips' effects and masks were",
        "left out",
    );
    report.count(
        count(&|clip| !project.clip_keyframes(clip.id).is_empty()),
        "clip's keyframes were",
        "clips' keyframes were",
        "left out",
    );
    report.count(
        count(&|clip| clip.transform != ClipTransform::default()),
        "clip's Motion settings were",
        "clips' Motion settings were",
        "left out",
    );
    report.count(
        count(&|clip| project.clip_blend_mode(clip.id) != ClipBlendMode::default()),
        "clip's blend mode was",
        "clips' blend modes were",
        "left out",
    );
    report.count(
        count(&|clip| project.clip_fades(clip.id) != ClipFades::default()),
        "clip's fades were",
        "clips' fades were",
        "left out",
    );
    report.count(
        count(&|clip| !project.clip_audio_effects(clip.id).is_empty()),
        "clip's audio effects were",
        "clips' audio effects were",
        "left out",
    );
    report.count(
        count(&|clip| project.clip_time_remap(clip.id).is_some()),
        "clip's time remapping was",
        "clips' time remapping was",
        "left out: it plays at its average speed",
    );
    note_transitions_left_out(project, sequence, report);
    report.count(
        sequence.titles.len(),
        "title was",
        "titles were",
        "left out",
    );
    report.count(
        project.captions(sequence.id).len(),
        "caption was",
        "captions were",
        "left out: export them as SRT or WebVTT",
    );
    report.count(
        sequence
            .tracks
            .iter()
            .filter(|track| {
                track.kind == TrackKind::Audio
                    && project.track_audio(track.id) != TrackAudio::default()
            })
            .count(),
        "audio track's level and pan were",
        "audio tracks' levels and pans were",
        "left out",
    );
}

/// Transitions other formats cannot show as they are: dips and the moving
/// and shaped kinds, which become dissolves, and their settings.
fn note_transitions_left_out(project: &Project, sequence: &Sequence, report: &mut Report) {
    report.count(
        sequence
            .transitions
            .iter()
            .filter(|transition| {
                !matches!(
                    transition.kind,
                    TransitionKind::Dissolve
                        | TransitionKind::ConstantPower
                        | TransitionKind::ConstantGain
                        | TransitionKind::ExponentialFade
                )
            })
            .count(),
        "dip, wipe, push, slide, iris or clock wipe was",
        "dips, wipes, pushes, slides, irises and clock wipes were",
        "written as a dissolve",
    );
    report.count(
        sequence
            .transitions
            .iter()
            .filter(|transition| {
                project.transition_settings(transition.id)
                    != prism_project::TransitionSettings::default()
            })
            .count(),
        "transition's direction, softness or colour was",
        "transitions' directions, softness or colours were",
        "left out",
    );
}
